# SubBake usage guide

This guide describes the current Rust CLI. SubBake is an independent codebase;
older Python command shapes are not authoritative.

See [Terminal Studio](terminal-studio.md) for `sbake tui [PATH]` and the optional `--tui` monitor for translate and batch.

See [Subtitle alignment](alignment.md) for `sbake align`, F7 timing review and offline verification.

## What SubBake does

SubBake has five primary workflows:

1. Translate subtitle or text files.
2. Translate an existing text or bitmap subtitle stream inside a media container.
3. Transcribe audio or video with local Qwen3-ASR.
4. Safely refine a translated subtitle with deterministic validation and a
   previewable line diff.
5. Run an interactive terminal agent that can inspect a project and invoke the
   same translation and transcription services under approval and file-safety
   rules.

`translate` never turns media audio into subtitles. Use `transcribe` for
speech-to-text only, or `pipeline` for transcription followed by translation.

## Installation

### Precompiled Linux x64 archive

The GNU archive requires glibc 2.35 or newer. Download the archive and
checksum file, then verify the package before installation.

```bash
release_version="0.2.0-alpha.1"
release_target="x86_64-unknown-linux-gnu"
archive="subbake-v${release_version}-${release_target}.tar.gz"
curl -LO "https://github.com/heyifan142857/subbake-rust/releases/download/v${release_version}/${archive}"
curl -LO "https://github.com/heyifan142857/subbake-rust/releases/download/v${release_version}/SHA256SUMS"
sha256sum --check --ignore-missing SHA256SUMS
tar -xzf "$archive"
install -Dm755 "subbake-v${release_version}-${release_target}/sbake" "$HOME/.local/bin/sbake"
```

The archive does not include FFmpeg, bubblewrap, Tesseract, Qwen3-ASR or
speech recognition models.

### Install from source

Install Rust 1.88 or newer. Official CI and release builds pin Rust 1.100.0.
FFmpeg and ffprobe are required for media inspection, transcription preparation,
and embedded subtitle operations.

```bash
git clone https://github.com/heyifan142857/subbake-rust.git
cd subbake-rust
cargo install --path crates/subbake-cli
```

Install without the interactive agent when only non-interactive commands are
needed:

```bash
cargo install --path crates/subbake-cli --no-default-features
```

Confirm the installation:

```bash
sbake --version
sbake --help
```

### FFmpeg for media operations

FFmpeg supplies both the `ffmpeg` and `ffprobe` commands used by SubBake.
Install the package for your platform:

```bash
# Debian / Ubuntu
sudo apt install ffmpeg

# Arch Linux
sudo pacman -S ffmpeg

# Fedora (official repository build)
sudo dnf install ffmpeg-free
```

Fedora's official `ffmpeg-free` package provides both commands but intentionally
supports fewer codecs than some third-party FFmpeg builds. If SubBake reports a
missing decoder after installation, use an FFmpeg build permitted by your
system's repository and codec policies.

Verify that both commands are visible before processing media:

```bash
ffmpeg -version
ffprobe -version
```

If either command is missing, SubBake and the interactive Agent name the
missing dependency and verification commands instead of returning a raw
process-spawn error. Platform-specific installation commands remain in this
guide rather than being hard-coded into runtime errors.

### Tesseract for bitmap subtitles

Translating PGS, VobSub, or DVB bitmap subtitles requires the external
Tesseract executable and trained language data for the language shown in the
source subtitle. The source language data is required, not merely the target
translation language.

Install the engine plus the languages you need. For example, for English and
Simplified Chinese:

```bash
# Debian / Ubuntu
sudo apt install tesseract-ocr tesseract-ocr-eng tesseract-ocr-chi-sim

# Arch Linux
sudo pacman -S tesseract tesseract-data-eng tesseract-data-chi_sim

# Fedora
sudo dnf install tesseract tesseract-langpack-eng tesseract-langpack-chi_sim
```

Verify both the executable and languages before starting a long translation:

```bash
tesseract --version
tesseract --list-langs
```

Common Tesseract language identifiers include `eng`, `chi_sim`, `chi_tra`,
`jpn`, and `kor`. If the language list does not contain the identifier needed
by the selected subtitle stream, install that language package and retry. See
the [official Tesseract installation guide](https://tesseract-ocr.github.io/tessdoc/Installation.html)
for more language packages.

### Platform support

SubBake supports Linux only. Arbitrary FFmpeg codec builds are outside the current compatibility
guarantee. Platform bug reports should include the OS version, CPU architecture,
terminal, FFmpeg and Qwen3-ASR versions, and the smallest reproducing command.

## Configuration

### Discovery and precedence

SubBake resolves configuration in this order:

1. Built-in defaults.
2. The `[defaults]` section of the selected configuration file.
3. The selected `[profiles.<name>]` section.
4. Explicit CLI flags.

Use `--config <PATH>` to select a file directly. Without that flag, SubBake
checks the user configuration location and then the current directory:

- `$XDG_CONFIG_HOME/subbake/config.toml` when set;
- otherwise `$HOME/.config/subbake/config.toml`;
- `./subbake.toml`;
- `./.subbake.toml`.

### Generic version 3 configuration

Backend names and profile names are local identifiers. They do not select a
wire protocol; set `api_format` explicitly for every non-mock backend.

```toml
version = 4
default_profile = "standard"

[defaults.translation]
source_language = "Auto"
target_language = "English"
mode = "turbo"
ocr_correction = "auto"
model_repair = true
model_repair_attempts = 2

[defaults.output]
bilingual = false

[defaults.agent]
max_steps = 64
auto_approve_commands = false

[backends.primary]
id = "provider-id"
model = "translation-model"
api_format = "openai_chat"
base_url = "https://api.example.com/v1"
api_key_env = "SUBBAKE_PRIMARY_API_KEY"
timeout_seconds = 120

[backends.quality-review]
id = "review-provider-id"
model = "review-model"
api_format = "anthropic_messages"
base_url = "https://review.example.com/api"
api_key_env = "SUBBAKE_REVIEW_API_KEY"
timeout_seconds = 180

[profiles.standard]
translator = "primary"

[profiles.cinema]
translator = "primary"
reviewer = "quality-review"

[profiles.cinema.translation]
mode = "cinema"
target_language = "English"

[profiles.local-transcription.transcription]
model = "qwen3-asr-0.6b"

```

Supported `api_format` values are:

- `openai_chat`
- `openai_responses`
- `anthropic_messages`
- `gemini_generate_content`

`endpoint_url` may be used instead of `base_url` when a provider requires a
complete endpoint. Custom authorization can be configured with `auth_header`
and `auth_prefix`.

### Secrets

The CLI and Studio share provider definitions. Studio stores new API keys
in the system keyring and writes a `secret-service:` reference in `api_key`.
The CLI needs `secret-tool` and access to the same unlocked Secret Service
session to use that reference. It is bound to the provider, protocol, host
and endpoint. Changing these requires entering the key again. The CLI
ignores the user interface settings in `[desktop]`.

Set `backend` under `[defaults.agent]` or `[profiles.NAME.agent]` to a saved
backend name for independent Agent decisions. Omit it to follow the translator.
Set `disable_thinking = true` in that section to disable DeepSeek thinking on
Chat or Messages decision requests.

For headless use, prefer `api_key_env` over inline `api_key` values:

```bash
export SUBBAKE_PRIMARY_API_KEY="replace-with-a-secret"
sbake provider check --profile standard
```

The normal `sbake` CLI does not automatically load a project `.env` file. Set
variables through the shell, operating-system service configuration, or a
secret manager. The ignored live-evaluation test has a separate, narrowly
scoped `.env` loader documented in [Agent evaluation](agent-evaluation.md).

Never commit real keys, authorization headers, private-key material, or a
configuration containing inline credentials.

### Validate a backend

Validate a profile before starting a long run:

```bash
sbake provider check --config /path/to/config.toml --profile standard
```

A backend can also be checked without a stored profile:

```bash
export SUBBAKE_PROVIDER_API_KEY="replace-with-a-secret"
sbake provider check \
  --provider provider-id \
  --model model-id \
  --api-format openai_chat \
  --base-url https://api.example.com/v1 \
  --api-key-env SUBBAKE_PROVIDER_API_KEY
```

## Interactive agent

Start a new session:

```bash
sbake
# Equivalent:
sbake agent
```

Resume the latest session or a known session ID:

```bash
sbake resume
sbake resume SESSION_ID
```

Important interactive controls include:

- type `@` and pick from the suggestion list (Tab or Enter completes the token)
  to reference a workspace file, or drag files from your file manager into the
  terminal window to insert `@file` tokens; the submitted prompt uses the resolved
  file paths and the Agent reads them with its file tools;
- `/profile` and `/model` for backend/profile selection;
- `/sessions` and `/history` for persisted session navigation;
- `/plan` or Shift+Tab to toggle plan mode;
- `/undo` to restore the latest supported mutation when its files are unchanged;
- `/clear`, `/help`, and `/exit`;
- while work is active, Enter queues the composer input for the next turn;
- while work is active, Esc sends non-empty composer input into the current
  turn; it interrupts an in-flight model request, but lets an already-running
  tool finish safely before the agent follows the new instruction;
- Esc with an empty composer cancels the active operation cooperatively.

Mutating plans require an explicit approve/reject/revise decision. Commands
outside the strict read-only auto-run set require command approval. Project file
operations reject path traversal, project escape, protected runtime/VCS paths,
and common credential paths. Default `subbake.toml`/`.subbake.toml` files and
session-selected configuration files are protected from generic file tools;
use `/config` to inspect or update settings without sending inline secrets to
the model.

On Linux, `run_command` sees a filtered project view plus system executables,
libraries, certificate/DNS files and the standard Rust toolchain/cache. It does
not expose project symlinks, sockets, directories marked by `CACHEDIR.TAG`
(such as Cargo build caches), protected VCS/runtime directories, or
unrelated host files. Commands relying on those paths (including Git metadata)
will fail explicitly. Custom executables outside the system PATH and standard
`~/.cargo/bin` are not automatically exposed. Retained artifacts must still be
written through declared output aliases. Each command output stream retains
at most 64 KiB of its first and last bytes, with a visible truncation marker.
Other external-process capture is limited to 64 MiB per stream and fails on
overflow; structured responses are never silently truncated. Cancellation and
command timeouts cover pipe draining after the main process exits.

Undo of an overwrite rename restores both the source and the previous
destination. Renaming a path to itself is rejected. Undo checks recorded content
fingerprints, including both rename paths, before modifying any member of a
group. A conflict preserves current files. Agent sessions use version 3 and
require these fingerprints. Older sessions are excluded from the session list
and cannot be resumed; start a new session after upgrading.

Agent batch translation processes only its authorized file selection. It does
not follow directory symlinks or enter protected directories. Each completed
output is recorded immediately and remains undoable if a later file fails or
the batch is cancelled. Internal backup and command staging directories reject
symbolic links, including links introduced after the session starts.

Plans persist an operation ID before executing each tool. Successful completion
and plan progress are saved together. If an operation fails or is interrupted
with an uncertain outcome, inspect its results or use `/undo`, then revise or
reject the plan; approving it again does not blindly repeat the operation.

Profile switching through either the picker, `/profile`, or a model tool builds
the replacement backend before saving the change. A failed build or save keeps
the previous profile and backend. Successful model-tool switches use the new
backend for subsequent model requests, including within the same turn.

Before the agent translates or transcribes a specific MKV, MP4/M4V/MOV, or
WebM file, it performs a read-only ffprobe inspection of embedded subtitle
streams. The resulting stream index, codec, language, title, default/forced
flags, and text/OCR support guide source selection; the inspection itself does
not extract or modify media.

## Translate subtitle files

Supported subtitle/text formats include SRT, VTT, ASS/SSA, TTML/DFXP, and TXT.

```bash
sbake translate episode.srt \
  --profile standard \
  --target-lang English \
  --output episode.en.srt
```

Create bilingual output or select another subtitle format:

```bash
sbake translate episode.ass \
  --target-lang English \
  --bilingual \
  --bilingual-font-scale 0.85 \
  --output-format ass \
  --output episode.bilingual.ass
```

Use `--dry-run` to prepare work without provider calls. Provider request and
token budgets can stop a run before its next request:

```bash
sbake translate episode.srt \
  --dry-run \
  --max-requests 20 \
  --max-tokens 50000
```

Resume and request caching are enabled by default. Disable them for an isolated
run:

```bash
sbake translate episode.srt --no-resume --no-cache
```

Useful tuning flags include `--batch-size`, `--batch-token-budget`,
`--request-token-budget`, `--confirmed-context-lines`,
`--confirmed-context-token-budget`, `--translation-concurrency`, `--retries`,
`--model-repair`, `--model-repair-attempts`, `--glossary`, and
`--timeout-seconds`. Model repair is a constrained retry stage for invalid
translation or review output; it is unrelated to the interactive terminal
agent. Run `sbake translate --help` for the current flag surface.

### Translation modes

Modes are semantic presets rather than branding aliases:

| Mode | Primary goal | Default behavior |
| --- | --- | --- |
| `economy` | Cost and throughput | Large self-contained batches, strict semantic deduplication, one corrected retry before structural splitting, fewer model stages |
| `turbo` | Latency/quality balance | Adaptive concurrency, strict semantic deduplication, neighboring source context, bounded confirmed prior translations, lightweight name alignment |
| `cinema` | Quality and consistency | Scene-aware scheduling, strict semantic deduplication, cross-scene repeated-source consistency review, strict terminology preflight, online terminology, timing-aware full review, language-aware readability defaults |

Semantic deduplication requires normalized source text, neighboring source text, and available
speaker, ASS style/layer, and cue-setting metadata to match. Cinema additionally exposes other
occurrences of the same source text to the reviewer as read-only consistency context. Equivalent
occurrences should remain identical, while speaker-, purpose-, register-, or scene-dependent
differences remain allowed.

Select a mode explicitly when reproducibility matters:

```bash
sbake translate episode.srt --mode economy
sbake translate episode.srt --mode turbo
sbake translate episode.srt --mode cinema
```

Explicit profile and CLI settings override preset defaults. All modes retain
deterministic ID/count alignment, formatting-marker preservation, required
glossary enforcement, final validation, cancellation, and cache/resume
isolation.

`request_token_budget` caps the estimated complete prompt plus JSON response and
splits an oversized batch before a provider side effect. `confirmed_context_lines`
and `confirmed_context_token_budget` bound rolling translated context. Cinema
fails when requested terminology preflight is unavailable or fails; set
`allow_degraded_preflight = true` or pass `--allow-degraded-preflight` to opt in
to the previous best-effort behavior.

### Cinema proofreading

```bash
sbake translate movie.srt --mode cinema --target-lang Chinese --review full --bilingual
```

With terminology preflight enabled (the Cinema default), the model reads all
subtitle cues in chronological blocks of up to 96. Each block receives the
previous synopsis and relevant character notes. Smaller blocks are used when
the request budget requires it. Each analysis request uses the configured
backend and counts toward request and token limits on a cache miss. The
resulting `document_guide.json` in the run directory includes the cumulative
synopsis, relationships, forms of address, and speaking styles. Translation
and review prioritize explicitly labeled speakers. Unlabeled dialogue may
lack enough evidence to assign a voice. Analysis uses text and speaker
metadata only. It does not inspect video frames or identify voices by sound.

Cinema checks text subtitle and ASR cues before translation. A small spelling
list covers selected Chinese and English mistakes. For English or automatic
source detection, a capitalized word seen in one cue can also be checked
against a unique spelling seen in at least three cues that differs by one
letter. The model sees two neighboring cues on either side and can accept
the exact suggestion or keep the original. This does not verify dialogue
against audio. Plain TXT and bitmap OCR retain their existing paths.

The original file stays intact. Accepted corrections feed terminology,
translation and bilingual output. Inspect `source_correction_report.json`
in the run directory for original and corrected lines. Dry runs skip source
proofreading. Source checks can make additional requests even with translation
review off.

With Cinema and full review, Chinese output receives dialogue editing and
a spelling check in the same review request for every cue, in batches of
up to 16. This can increase token usage and runtime. Choose Turbo for the
previous faster workflow.

### Review and readability limits

Enable targeted or full model review:

```bash
sbake translate episode.srt --review targeted
sbake translate episode.srt --review full
```

Existing output files are preserved by default. Replace one explicitly with
`--overwrite`:

```bash
sbake translate episode.srt --overwrite
```

When a profile specifies a reviewer backend, that backend performs review.
Otherwise the translator backend is reused.

Reject output that exceeds configured subtitle constraints:

```bash
sbake translate episode.srt \
  --max-characters-per-second 20 \
  --max-characters-per-line 42 \
  --max-lines 2
```

## Safely edit translated subtitles

Refine a generated translation without changing subtitle IDs, order, timing,
formatting markers, factual numbers, required glossary terms, or configured
readability limits:

```bash
sbake edit episode.translated.srt \
  --instruction "make the dialogue more conversational"
```

Preview and validate the complete proposed edit without writing the file:

```bash
sbake edit episode.translated.srt \
  --instruction "shorten lines that read too quickly" \
  --dry-run
```

The command prints a per-entry before/after diff. Generated
`.translated.*`/`.bilingual.*` names are required by default; use
`--allow-non-generated` only when intentionally editing another subtitle.
When `--glossary` is supplied, its terms are hard validation requirements.

## Translate an embedded subtitle stream

MKV, MP4/M4V/MOV, and WebM inputs may be used when they already contain a
supported text subtitle stream or a PGS, VobSub, or DVB bitmap subtitle stream:

```bash
sbake translate movie.mkv \
  --subtitle-stream 3 \
  --target-lang English
```

Text subtitles are extracted directly. Bitmap subtitles are rendered and OCRed
with Tesseract while retaining their timing, then pass through the normal
translation and validation pipeline. Before terminology extraction and
translation, SubBake corrects only suspicious OCR cues. `auto` resolves to
deterministic-only correction in Economy and deterministic plus model correction
in Turbo and Cinema. Override it in configuration with
`translation.ocr_correction = "off"|"deterministic"|"model"` or on the command
line:

```bash
sbake translate movie.mkv --ocr-correction deterministic
```

The model receives only candidate subtitle text, confidence/reasons, and two
read-only neighboring cues on each side. It does not receive media, images, or
paths. Corrected source text is used by terminology, translation, review,
translation memory, and bilingual rendering; cue IDs, timing, line count,
formatting, and standalone numbers remain protected. The original OCR text,
word confidence, reasons, corrections, fallback errors, and route fingerprint
are recorded in the runtime `ocr_correction_report.json`. Dry runs report the
candidate and planned request counts without calling a model or writing the
report.

Turbo falls back to deterministic output with a warning if model correction
fails. Cinema blocks output. An explicit `model` override follows the same
failure policy for the selected translation mode. SubBake copies existing
streams, verifies the output, and atomically replaces the source container by
default. Preserve the source and write a separate translated container with:

```bash
sbake translate movie.mkv \
  --subtitle-stream 3 \
  --preserve-source-container \
  --output movie.translated.mkv
```

If the media has neither a supported text track nor a usable bitmap track,
`translate` reports that boundary instead of silently transcribing audio. Use
`pipeline` only when speech recognition is actually intended.

## Batch translation

Translate a directory:

```bash
sbake batch ./subtitles --profile standard --target-lang English
```

Common controls:

```bash
sbake batch ./subtitles --recursive
sbake batch ./subtitles --overwrite
sbake batch ./subtitles --fail-fast
sbake batch ./subtitles --retry-failed /path/to/batch-manifest.json
```

Batch runs keep a manifest and can continue after individual file failures
unless `--fail-fast` is used.

## Local speech models

Install uv, FFmpeg and Python 3. On the first explicit model install, SubBake
looks for Python 3.12. If missing, it uses `uv python install --no-bin` inside
`$XDG_DATA_HOME/subbake/runtimes/python` (defaulting to
`~/.local/share/subbake/runtimes/python`). This leaves the system interpreter
and PATH unchanged. The private CPU environment uses PyTorch and qwen-asr.
Use `SUBBAKE_ASR_PYTHON` for a preconfigured CUDA environment and
`SUBBAKE_MODELS` to override the snapshot directory.

The first install can spend several minutes preparing dependencies before
weight download starts. Allow access to uv's Python distribution, the PyTorch
CPU index, your Python package index and Hugging Face. If transfer stops,
repeat the same install command. SubBake resumes a partial file when the
server supports byte ranges, then verifies the complete file against the
pinned manifest before publishing it. The 0.6B ASR weights alone require
about 1.88 GB. The optional aligner provides finer timestamps.
See [local model tests](local-models.md).

```bash
sbake models list
sbake models install qwen3-asr-0.6b
sbake models install qwen3-forced-aligner-0.6b
sbake models verify qwen3-asr-0.6b
sbake models uninstall qwen3-asr-0.6b
```

Use `sbake config migrate --config PATH` to back up and migrate a v3 configuration.

## Transcription

Transcribe media without translation:

```bash
sbake transcribe interview.mp4 \
  --language English \
  --segmentation smart \
  --model qwen3-asr-0.6b --device auto \
  --format srt \
  --output interview.srt
```

Transcription also preserves an existing output unless `--overwrite` is
passed explicitly.

The spoken-language default is `Auto`. Set `--language en` when it is known
to avoid automatic language detection on short or noisy dialogue. This controls
recognition, not the translation target. An explicit `--language Auto` overrides
a profile's fixed language. Auto detection runs independently for each audio
chunk; JSON results report the actual language of every chunk.

Profiles and defaults can configure the same policy:

```toml
[defaults.transcription]
language = "Auto"
segmentation = "smart"
filter_silence_markers = true

[profiles.english.transcription]
language = "en"
```

Qwen3-ASR returns text and optional token timestamps. Use `--approximate` to skip alignment. The smart segmentation policy splits within segments
at safe word boundaries using pauses, sentence endings, duration, and Unicode
text length. It never asks a translation model to invent source timestamps.
Token timestamps are estimates, not forced alignment: if text or timing cannot
be aligned safely, the entire original segment is retained and the fallback
reason is reported. `--segmentation segment` keeps original segment boundaries.
Neither strategy can recover speech already missing from speech recognition's recognition.

Recognition JSON and derived stable cues are cached separately beneath the
runtime root's `cache/transcription/`. Changing segmentation reuses raw JSON;
changing media/model/binary contents, language, or chunk parameters invalidates
recognition reuse. Source cache keys do not depend on translation mode or output
format. Use `--no-cache --no-resume` to force fresh recognition without saving
source artifacts; either flag alone disables only its respective layer.
`--json` includes per-chunk languages, fallback diagnostics, source text ranges,
boundary overlaps, and paths to retained raw JSON. In the `sources` array, entry N corresponds to
stable cue ID `c{chunk:04}-{N:06}` before optional marker cleanup.

Use an existing timed sidecar instead of running Qwen3-ASR:

```bash
sbake transcribe interview.mp4 \
  --sidecar transcript.vtt \
  --format srt \
  --output interview.srt
```

Long media is processed in overlapping chunks. SubBake assigns original segments
to chunk cores by their midpoint before resegmentation, checks coverage, and does
not publish an obviously incomplete final subtitle. Independent recognition of
overlapping audio can still disagree; chunk ownership is not forced alignment.
Every chunk is transcribed from its complete audio waveform. For container
media, the selected audio stream's `start_time` is added back after FFmpeg
normalization so a delayed audio track does not produce a globally early
subtitle.

## Transcription and translation pipeline

For a local movie, try:

```bash
sbake pipeline movie.mp4 --mode cinema --source-lang English --target-lang Chinese --bilingual
```

With automatic input selection, `pipeline` checks the video directory before
probing embedded subtitles or starting ASR. It prefers matching language tags
such as `movie.en.srt` and `movie.eng.srt` for an explicit source language,
then an exact stem such as `movie.ass`. In Auto mode the exact stem ranks
first. Only parseable timed files are considered. Script and bilingual
checks sample the first 80 nonempty cues. This does not verify audio sync.
Generated translated/bilingual suffixes, symlinks and files above 16 MiB
are skipped. A tie at the highest usable rank falls back to the ordinary
media workflow. Select a subtitle file directly to resolve ambiguity.
An explicit subtitle track, transcription sidecar or container output
bypasses automatic discovery. A discovered subtitle uses the normal
subtitle output name and leaves the movie untouched. No network search is
performed. The selected text is processed by the configured model.

Use `pipeline` when the input may require transcription before translation:

```bash
sbake pipeline lecture.mp4 \
  --transcribe-language Auto \
  --transcribe-model qwen3-asr-0.6b \
  --target-lang English \
  --output lecture.en.srt
```

`pipeline` accepts translation options plus transcription-specific flags such
as `--transcribe-format`, `--sidecar`, and `--device`. Use `--transcribe-segmentation smart|segment` to select
source segmentation. Existing subtitle/sidecar input retains its cue boundaries.

All three translation modes consume the same stable source cues (IDs, text,
order, and timing). Economy buffers them into larger translation groups; Turbo
starts translation as each stable chunk arrives; Cinema finishes the source
before scene-aware planning and review. Translation batches may regroup cues
for context but cannot change their source identities or timing. Explicit
preflight/dry-run settings can also require the sequential path.

Recognition and translation groups have separate resume state. Mode changes may
reuse recognition but never reuse incompatible translation state; translation
group fingerprints include exact source cues and confirmed-translation context.
Completed groups re-enter the core Resume/final-validation path rather than
trusting a previously rendered subtitle. Structured source documents preserve
stable IDs and speaker metadata across translation-format boundaries.

## Subtitle quality commands

Run deterministic reference-free timing and readability checks:

```bash
sbake qa candidate.srt
sbake qa candidate.srt --json --fail-on warning
```

Output-producing commands can apply the same threshold before publication:

```bash
sbake translate episode.srt --qa-fail-on warning
sbake batch season/ --recursive --qa-fail-on error
sbake transcribe interview.mp4 --qa-fail-on warning
sbake pipeline movie.mkv --qa-fail-on error
```

`never` is the default. `error` blocks structural timing failures; `warning`
also blocks readability findings. A failed gate leaves the requested output
unpublished, while JSON results include the QA report for successful runs.

Transcription post-processing normalizes repeated whitespace and spaces before
punctuation by default. It also recognizes speech recognition-style prefixes such as
`[SPEAKER_01]`, preserves the visible label, and records it as structured
speaker metadata for translation context. Use `--no-normalize-transcript` or
`--no-speaker-labels` to disable either behavior; profile configuration accepts
`transcription.normalize_text` and `transcription.speaker_labels` as well.
Only explicit empty/silence markers are filtered by default; disable this with
`--no-filter-silence-markers`. Repeated dialogue and low-probability words are
retained. Suspected repetitions are diagnostic, not grounds for deletion.
The old `filter_hallucinations` setting and CLI switches are rejected.

Current CLI checks include empty text, invalid/overlapping timing, reading
speed, line length/count, and repeated segments.

Compare a candidate with a reference:

```bash
sbake evaluate candidate.srt reference.srt
sbake evaluate candidate.srt reference.srt --json
```

The current CLI reports deterministic chrF and mechanical MQM-style structural
findings. The richer Rust evaluation APIs for translation hard constraints,
document consistency, and transcription WER/CER/timing metrics are documented
in [Subtitle and transcription evaluation](subtitle-evaluation.md); they are not
yet exposed as the complete `sbake evaluate` CLI report.

## Glossary and translation memory

Inspect, export, import, or prune runtime memory associated with a target:

```bash
sbake memory inspect episode.srt
sbake memory export episode.srt memory-bundle.json
sbake memory import episode.srt memory-bundle.json
sbake memory prune episode.srt --yes
```

Bundles have a versioned JSON shape. Import merges entries without replacing
existing local values; prune removes blank mappings.

## Runtime inspection and cleanup

Inspect the exact runtime locations associated with an input before cleaning:

```bash
sbake runtime inspect episode.srt
```

Cleanup is explicit and requires `--yes`:

```bash
sbake runtime clean episode.srt --runs --yes
sbake runtime clean episode.srt --cache --yes
sbake runtime clean episode.srt --glossary --yes
sbake runtime clean episode.srt --all --yes
```

## Provider-managed overnight batches

Provider-managed asynchronous economy batches are a separate workflow:

```bash
sbake overnight submit episode.srt --mode economy --profile batch-profile
sbake overnight status /path/to/manifest.json --profile batch-profile
sbake overnight collect /path/to/manifest.json --profile batch-profile
```

The current implementation supports OpenAI Batch through `openai_chat` or
`openai_responses`. The saved manifest contains no API secret. Collection
verifies that the source subtitle has not changed before publishing output.

## Project and season preflight

Before translating a season or a multi-file project, build an inventory and
consistency report:

```bash
sbake project season/ --recursive --output season-report.json
sbake project season/ --recursive --json
sbake project season/ --recursive --fail-on warning
```

The versioned manifest classifies source files as pending, translated, or
bilingual; records segment counts and QA findings; verifies source/output ID
alignment; and detects identical source lines with divergent translations
across episodes. `--fail-on` makes QA and consistency findings suitable for CI.

## Structured output and automation

Translation, QA, and evaluation workflows that support `--json` should be used
for scripts and CI. Treat documented JSON versions as contracts, preserve the
complete report, and record the SubBake build identity with benchmark results.

For commands not covered here or after upgrading, use the installed binary as
the source of truth:

```bash
sbake --help
sbake <COMMAND> --help
```

Command names, summaries, primary options, and subcommands come from one
declarative command specification. Generate completion from that same source:

```bash
sbake completion bash
sbake completion zsh
sbake completion fish
sbake completion powershell
```

## Troubleshooting

### Provider validation fails

Run `sbake provider check` with the exact config/profile used by the workload.
Confirm the wire protocol, endpoint, model ID, API-key environment-variable
name, and timeout. Avoid placing a secret directly in a command because command
arguments may be retained by shell history or process inspection.

### Media translation reports no subtitle stream

`translate` accepts supported text subtitle streams and PGS/VobSub/DVB bitmap
streams that Tesseract can OCR. Select the correct stream with
`--subtitle-stream`; use `pipeline` only when speech transcription is required.

### Transcription cannot find a model

Run `sbake models list` and verify the snapshot and Python environment.

### A run resumes unexpected work

Inspect its runtime state with `sbake runtime inspect <TARGET>`. Use
`--no-resume --no-cache` for a fully isolated translation, or clean only the
specific runtime categories that should be discarded.

### Output validation fails

Validation failures are intentional safety boundaries. Check missing/reordered
IDs, formatting markers, changed factual values, required glossary terms,
reading-speed limits, and line limits before retrying with weaker model stages.

## Development and evaluation

Run the required project checks:

```bash
cargo fmt --check
cargo clippy --workspace --exclude subbake-desktop --all-targets -- -D warnings
cargo test --workspace --exclude subbake-desktop
```

Evaluation documentation:

- [Agent evaluation](agent-evaluation.md)
- [Subtitle and transcription evaluation](subtitle-evaluation.md)

## Checkpoint integrity

New translation checkpoints store immutable batches under `shards-v1/` in the
run directory. Version 6 `run_state.json` names the exact batches and their
SHA-256 checksums. Resume reads the accepted manifest even if another run
publishes a newer state; unpublished batches cannot change an older checkpoint.
The latest published state is still the default Resume candidate for an input.
Older states and padded batch files remain readable and are retained when a
checkpoint is upgraded. Use runtime cleanup to remove obsolete run artifacts.
