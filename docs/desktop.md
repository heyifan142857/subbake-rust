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

## Interface style guardrails

SubBake Studio is a desktop workbench, not a marketing page or a chatbot landing
screen. Keep changes aligned with these rules (adapted from UIZZE `anti-ui-slop`,
Hallmark's app-screen rules, and `anti-slop-design`):

- **Product furniture over templates.** The primary objects are timecodes, cue
  numbers, Original/Translation columns and the queue. Build hierarchy with type
  weight, spacing, alignment and hairlines, not cards around pages or boxes inside
  other boxes. Prefer flat setting/switch rows on the panel surface.
- **Theme tokens only.** Colors come from `Theme` (built-in palettes in
  `themes.rs`, defaulting to Bake); never add ad-hoc hex hues, purple/blue accents
  in the default theme, decorative gradients, glows or blurred icon tiles. Extra
  theme families are opt-in from Settings, and user CSS overrides flow through
  `Theme`. Use one radius per nesting level (`t.radius` outside, inner radius
  smaller by the inset), and keep the primary filled button style scarce (one per
  task view).
- **Restrained accent and icons.** Accent marks the primary action, active
  selection and meaningful state, not one colored word inside a title. Icons
  appear only where they identify an object or action; header titles do not need
  a leading icon. Tooltips belong on icon-only or unfamiliar controls, not
  repeated verbatim on labeled buttons.
- **Plain labels and copy.** Labels, table heads and section headings use sentence
  case without tracked capitals (`Recent`, `Original`, not `RECENT`, `ORIGINAL`).
  Avoid middle-dot chains (`A · B · C`) and decorative status dots; separate
  columns with spacing instead. Avoid generic bot greetings such as
  "How can I help?" with a sparkle icon; empty states state plainly what belongs
  there or what domain task is available. Say a hint once, not again in a footer.
- **Counts and states without badge soup.** Tab counts are plain tabular numerals,
  not rounded pill badges, and never nest a badge inside another chip. Switch
  state can pair the switch with plain `On`/`Off` text. Keep live status dots only
  where they report real task state. Format shortcuts consistently (`Ctrl+P`,
  `Ctrl+Enter`); put them in tooltips or keycap hints instead of joining labels
  with a middle dot (`Align · F7`).
- **Motion is state, brief and interruptible.** Micro-interactions ~110–150 ms,
  panel slides critically damped around ~200 ms, exits faster than entrances.
  Mount animations keep stable IDs so typing/filtering never replays them.
  Respect both `prefs.motion` and the system `reduce_motion` setting; never add
  row cascades, hover scaling or ambient background motion.
- **Overlays and finish gate.** Escape dismisses the topmost open menu/dropdown
  before the surrounding panel. Before finishing UI work, run desktop unit
  tests, Clippy and the desktop smoke script, and inspect real window screenshots
  in dark and light bake themes plus a narrow window.

## Welcome and navigation

The welcome page shows **Open file** and **Open folder** buttons above recent
items, with shortcut hints along its footer. Press Ctrl+P to filter episodes by
name or number, or to reopen a recent file or folder.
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
including the Agent panel. The right end of the title bar has quick **Open file**
and **Settings** buttons, and the document tab strip ends with an **Open file**
button. The sparkle toggles Agent (Ctrl+J). **Settings** opens Appearance.
Appearance settings apply immediately and live under `[desktop]` in the user TOML
file (alongside terminal preferences). **Theme family** offers **Bake** (the
default original brown-and-amber palette), **Celadon**, **Ink & Seal** and
**Rosewood**, each with Dark, Light and System variants. **Window material** is
**Solid**, **Frosted** or **Transparent**: Frosted blurs the desktop behind the
window via Wayland background-effect/KDE blur protocols (with capability
probing) or the X11 `_KDE_NET_WM_BLUR_BEHIND_REGION` hint; macOS uses native window
blur. Stock GPUI 0.3 has no element-level backdrop blur, so popovers, menus and
dialogs stay opaque and blur strength on Linux comes from your compositor. Where
window blur is unsupported (or in headless mode), Frosted uses plain alpha
transparency without blur and Appearance shows a note explaining this.

**Surface opacity** adjusts the background and panel alpha from 0% to 100% with
no floor, using the full width of the slider track (the step buttons adjust by
1%). It is also shown under Solid; dragging it there switches material to
Transparent. Text and popovers always stay opaque. **Control corners** (Subtle 6 px by
default, Square 0 px, or Rounded 10 px) apply to buttons and fields inside the
window; **Window corners** (Square, Soft or Round) apply to the outer window,
which stays square when maximized. Drag the background opacity slider or use
the step buttons for 1% adjustments. Disable **Motion** under **Interaction**
for instant menus and panel toggling; **Motion pace** (Quick, Standard, Slow)
scales spring and transition durations, **Row density** (Compact, Regular,
Spacious) adjusts list rows and control heights, and **Page width** switches
settings pages between centered 720 px and wide 960 px columns.

**Typography** controls the interface font, subtitle font, timecode/monospace
font, interface scale (80% to 130%), and subtitle size (12 to 24 px), with a
live bilingual preview. Fonts default to `auto` so system fallbacks still cover
CJK text.

### Custom CSS

**Settings → Custom CSS** lets you override theme tokens from a stylesheet. Use
**Create template** to write a commented starter file to
`$XDG_CONFIG_HOME/subbake/theme.css` (existing files are never overwritten),
**Load** to read an external path, or edit directly in the inline editor and
press **Apply CSS**. External files are re-checked once per second and applied
automatically when their modification time changes. Cascade order is external
file first, then inline CSS (so inline overrides win). **Reload CSS** re-reads
the external file; **Clear CSS** removes both path and inline CSS. Applying
inline CSS validates syntax first; if it fails, the previous working CSS stays
active and the error is shown. Unknown selectors, properties or colors produce
non-fatal warnings listed below the editor.

GPUI renders native elements rather than a browser DOM, so CSS here is a token
override language, not arbitrary layout CSS. Supported pieces:

- Color formats: `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa` (alpha last),
  `rgb()`/`rgba()` (comma or space/slash syntax), `hsl()`/`hsla()`, named
  colors such as `white`/`transparent`, and `/* comments */`.
- Custom properties `--name: value` in any block, `var(--name)` and
  `var(--name, fallback)` references (nested expansion up to depth 16).
- Palette variables: `--bg`/`--background`, `--surface`, `--panel`, `--raised`,
  `--line`/`--border`, `--text`/`--foreground`, `--muted`, `--accent`,
  `--on-accent`, `--tint`/`--selected-bg`, `--danger`/`--error`,
  `--warning`, `--popover` (aliases listed in the template comments also work).
- Shape and typography variables: `--radius` (0 to 24 px), `--surface-opacity`
  (alpha applied to bg/surface/panel, e.g. `88%`), `--font-family` (overrides the
  interface font preference), `--font-scale` (percentage like `105%` or px like `17px`, clamped to 80–130%,
  overrides the interface scale preference), `--subtitle-font-family`, `--subtitle-size`
  (e.g. `17px`, overrides subtitle size preference).
- Selectors: `:root`, `html`, `body`, `window`, `.app`, `.workspace` accept
  `background`/`background-color` (sets `--bg`), `color` (sets `--text`),
  `border-radius`/`radius`, `font-family` and `font-size`. `.primary`,
  `.button-primary`, `.button.primary` and `button.primary` accept `background`
  (sets accent) and `color` (sets on-accent text). Token classes `.bg`, `.panel`,
  `.sidebar`, `.surface`, `.raised`, `.button`, `.line`, `.border`, `.text`,
  `.muted`, `.accent`, `.tint`, `.selected`, `.danger`, `.warning`, `.popover`
  and `.menu` set their matching palette field. `background`, `background-color`,
  `color`, `border-color` and `fill` set that token color, and
  `border-radius`/`radius` sets the global radius. Variables inside a rule
  block are collected first, then variables in source order, then selector
  rules in source order.

The last eight opened paths are stored separately in
`$XDG_STATE_HOME/subbake/recent.json` (default
`~/.local/state/subbake/recent.json`). **Clear history** clears those paths.
Studio does not read or migrate the old `studio.json` file.

## Panels and terminal

Use the bottom-left button to open a folder or toggle the project tree.
The right end of the status bar contains Terminal, Translation options and
Agent. An amber icon means the panel is open, even when it has no keyboard
focus. Options and Agent share one resizable right dock. Panels slide on a short,
critically damped spring; switching between Options and Agent keeps the dock width
and briefly fades in the new content instead of sliding the dock again. In a narrow
window the drawer backdrop fades with the drawer. Language, profile and setting
dropdowns open as floating overlays above the fields (flipping upward near the
bottom of the window) without pushing form fields down. Escape dismisses an open
dropdown or menu first, then the surrounding panel. The terminal opens below
the subtitle editor and can stay open alongside either panel.

Press **Ctrl + grave accent** or click the terminal icon to start a local
shell. Its initial directory is the current workspace, the standalone
file's parent or the launch directory. Hiding the terminal preserves the
running session, its working directory and scrollback. Drag the upper
edge to resize. Click inside to focus, use Ctrl+Shift+C to copy the visible
screen and Ctrl+Shift+V to paste. Ctrl+C interrupts a foreground command.
The trash button ends only the focused shell. Enter restarts an exited shell.
By default the dock follows the Studio theme and its standard 16 ANSI colors
(Studio's terminal appearance can also opt into the classic `xterm` palette).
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

**Settings → Terminal** separates live appearance options from new-session
options. Live options apply immediately to already-running shells: font family,
size (8 to 36 px), weight, line height percentage, ligatures (off by default),
cursor shape (Bar, Block, Underline, Hollow), ANSI color palette, minimum APCA
contrast (Off, 45, 60, 75; explicit RGB and palette-16+ colors are exempt),
scroll wheel multiplier, alternate-screen wheel scrolling and italic/underline
rendering.

Session options apply when a new shell starts (existing shells keep their
process): shell executable (detected shells or an explicit path, resolved via
`PATH` and checked for execute permission), command-line arguments (parsed
with quote and backslash handling without wrapping in `sh -c`), startup
directory mode (project or current file, project root, current file's folder,
home, or a custom path supporting `~`), extra `KEY=VALUE` environment lines,
`VIRTUAL_ENV` virtualenv path (injects `VIRTUAL_ENV` and prepends its `bin` to
`PATH`, before user env overrides), and scrollback line limit. Studio also
removes `SHLVL` and sets `SHELL`, `TERM` and `TERM_PROGRAM` for spawned shells.
The terminal runs with your user permissions and is independent of the Agent
sandbox. Only run commands you trust. No command is sent on opening a directory.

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

Ctrl+J opens or hides the Agent. Select a profile in the composer. Drag files
from the OS file manager or from the left **Files** list into the Agent panel
(or use **File** in the composer) to attach them as chips above the input;
remove a chip with its `x` button. The composer passes the attached file or
directory paths to the model explicitly and the Agent reads them with its file
tools. Dropping onto the Agent attaches instead of opening the file.
Assistant replies render Markdown and appear as they stream; adjacent tool calls
are paired with their results into collapsible process groups between replies.
Completed turns fold their process under a status row by default, while running,
failed or stopped turns keep it visible. The transcript follows the tail only when
pinned to the bottom and offers **Jump to latest** when scrolled up. The Agent uses
the folder or single file's parent as its project root. History and undo use
the same session store and file checks as the terminal. Mutations go through
plan mode. Review patch lines and action summaries before approving. Pause
translation and let the active task finish before approving writes or undoing.
A changed target invalidates the pending review. A live profile can incur charges.

## Settings

Open **Settings** with Ctrl+, or the top-left menu. Under **Interaction**, **Language** switches the interface between English and Simplified Chinese (`language` in desktop preferences, saved immediately). Studio and the CLI share
the v4 user configuration at `$XDG_CONFIG_HOME/subbake/config.toml` (default
`~/.config/subbake/config.toml`). A missing user file or one containing only
desktop preferences allows business settings to come from `subbake.toml` or
`.subbake.toml` in the launch directory. Provider and profile edits update the
selected file. Window and shell settings always use the user file. Project
files cannot select a shell. Offline preview and checks remain available if
the configuration fails to load.

### Set up a provider

1. Select **Providers** and a saved entry or **Add provider**. Presets are
   grouped into **Official** (13), **Aggregator** (6), **Local** (3) and **Other**
   (3: Mock, Custom OpenAI-compatible, Custom Anthropic-compatible) — 25 presets
   total. Give each saved model a unique name (letters, digits, `_` and `-`). The
   first provider in an empty configuration becomes the translation default.
2. Choose a **Credential mode**: **API key**, **Environment variable** or
   **No authentication**. For **API key**, paste the key; the eye reveals it on
   request. New keys are saved with `/usr/bin/secret-tool` in the Linux Secret
   Service keyring. Install `libsecret-tools` on Ubuntu or `libsecret` on Fedora
   and unlock your keyring. TOML contains an opaque reference. A failed keyring
   write stops the save. Replacing a key leaves the previous keyring item intact.
   Existing inline credentials stay inline until replaced. **Environment
   variable** reads a variable name such as `DEEPSEEK_API_KEY` from Studio's
   environment and removes the inline key or keyring reference on save. **No
   authentication** (`no_auth = true` in the backend TOML) sends no credential
   headers for local OpenAI- or Anthropic-compatible servers without API keys;
   if a key or env variable is also configured, the real key is still sent.
   Saving a backend with `no_auth = false` clears the flag.
3. **Fetch models** requests the model list from the API host without
   generating text and without spending tokens. Filter the returned list to
   hide embedding/rerank/TTS entries, select one or more models, or type custom
   model IDs. **Add to selected** and **Save selected models** batch-create one
   backend entry per selected model in a single atomic config write (a shared
   new API key writes to the keyring only once and is reused by reference). The
   first entry with the use-for-translation option becomes the translation
   default. **Test generation** sends a small JSON request and may incur
   charges. Both checks use the unsaved form. Use direct service URLs because
   provider requests do not follow redirects.
4. Select **Save provider** when editing a single saved entry before changing
   pages. Provider names must be unique within a batch save; editing an
   existing entry keeps its name read-only, and **Duplicate as new model**
   saves an additional model with the same connection while reusing the
   existing keyring reference. Model IDs are free-form text — any model name
   your endpoint supports can be entered directly.
5. Choose the translation and review models under **Translation**, along with
   languages, strategy, concurrency, caching and resume behavior. **Profiles**
   groups settings for reuse. **Agent** selects a separate decision model.
   Inherit follows the translation model. Thinking can be disabled for DeepSeek
   Chat and Messages.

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

- In the Agent composer, Enter adds a line and Ctrl+Enter sends. Drag files
  from the OS or the Files list into the panel, or click **File**, to attach
  files explicitly. Click a reference in an assistant reply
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
