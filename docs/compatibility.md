# Compatibility policy

SubBake `0.2.0-alpha.1` is the first public preview. Its compatibility boundary
distinguishes user data from command-line conveniences.

SubBake supports Linux only.

## Public preview baseline

- Configuration files use `version = 4`. Older pre-release configuration
  versions require explicit migration. Use `sbake config migrate --config PATH` for v3.
- Translation model-output repair uses `translation.model_repair` and
  `translation.model_repair_attempts`; the former `agent` names are not accepted.
- Translation modes are `economy`, `turbo`, and `cinema` and are selected with
  `--mode` or the profile's `translation.mode` setting.
- Interactive plan approval is a typed approve/reject/revise picker.
- The Linux x64 GNU release requires glibc 2.35 or newer.

## Transcription contract changes after alpha.1

- Qwen3-ASR uses a local Python 3.12 worker and a versioned JSON Lines protocol.
  Direct SRT/VTT output is no longer the recognition interchange format.
- `transcription.language` defaults to `Auto`; an explicit CLI/tool Auto wins
  over a profile language. `transcription.segmentation` defaults to `smart`.
- `filter_hallucinations` and the matching CLI switches are removed without
  aliases. Use `filter_silence_markers`; repeated dialogue is never discarded.
- Stable transcribed cue IDs and boundaries change. Recognition artifacts use
  a new versioned, content-addressed namespace; streaming pipeline contract
  version 3 does not reuse older shards. Old files remain untouched.
- Existing subtitle, memory, translation cache, and failure-log readers are
  retained. Agent sessions follow the version 3 contract described below.

## Persisted data

Persisted data is more expensive for users to replace than a CLI spelling.
Readers therefore retain the already implemented versioned compatibility for:

- `.subbake` run state and batch shards;
- request, review, and terminology caches;
- glossary and translation-memory data;
- failure and model-repair logs;
- overnight manifests.

Agent sessions are an explicit exception: only version 3 is supported. Versions
1 and 2 are rejected without migration and excluded from session discovery.

When a persisted shape changes, SubBake must either retain a backwards-compatible
reader or provide an explicit migration. It must never silently reinterpret an
older shape as a different current value.

## Checkpoint and undo updates

- Agent sessions use version 3. File-operation `post_state` fingerprints are
  mandatory; rename destinations require their own fingerprint and semantic
  undo data. Pending plans must explicitly store `in_flight_call_id` (null when
  idle). Incomplete current-version data is rejected when loading or saving.
  An existing in-flight ID with no completion requires inspection and plan
  revision or rejection, rather than automatic replay. Old session and undo
  shapes have no fallback reader.
- Completed batch outputs are recorded individually, including before batch
  cancellation. Undo group IDs are unique across operations even within one
  clock second. Backup paths must remain within real project storage directories;
  symlinked internal storage is rejected.
- New run-state files use version 6 with immutable `shards-v1` content references
  and SHA-256 integrity checks. Readers retain versions 1 through 5 and their
  padded or inline batch representations. Upgrading a checkpoint leaves legacy
  files intact; older executables cannot resume a version 6 checkpoint.
- Rename events require a `restore_renamed` semantic undo payload containing
  the prior destination backup, when present. Persisted backup references are
  project relative.
- Agent file protection now includes default and pinned configuration files.
  Linux command execution uses a filtered filesystem view and no longer exposes
  project symlinks, protected VCS/runtime directories, or arbitrary host paths.

## What is not legacy compatibility

The following behavior is part of normal runtime resilience and must not be
removed merely because a symbol or test uses the word `legacy` or `fallback`:

- traditional terminal key encodings used when CSI-u is unavailable;
- JSON tool-call fallback for model providers without native tool support;
- translator fallback when no separate reviewer is configured;
- deterministic provider-response aliases that repair common structured output;
- FFmpeg, Qwen3-ASR, and source-build fallbacks that support the pinned runtime.

## Removal policy during 0.x

Breaking CLI or configuration changes require a changelog entry and release-note
warning. Except for the explicit agent-session reset above, persisted-data readers
should only be removed after a migration exists
and every public release that could have written the older shape has reached the
documented end of its support window.
