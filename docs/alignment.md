# Subtitle alignment

Open an existing timed subtitle and press **F7** in Studio. In the desktop app, select **Auto sync** for speech activity, **Reference** to copy timings from another timed subtitle, or **Manual** for cue edits. To align an existing transcript to spoken words, cycle **Speech** to the language spoken in the recording and choose **Qwen**. Select the matching media file when prompted. The default audio stream is used.

The lower panel shows the proposed interval and review warnings. Drag a block or either edge. Use the arrows to navigate, ±50 ms to nudge the cue, and + or − to zoom. Audio modes show a normalized waveform and offer **Play** via ffplay. **Safe only** resets the review to the original automatic selection. Undo restores the previous decision. **Export** writes a sibling file such as episode.aligned.srt. Changing documents discards the in-memory review.

In Terminal Studio, press **F7** and use the following keys.

| Key | Action |
| --- | --- |
| m / r / s | Choose media, reference subtitle or signed shift in milliseconds |
| l / f | Cycle speech language and select media for Qwen |
| Up / Down | Move between cues |
| Left / Right | Shift a cue by 50 ms |
| Space / a / u | Toggle acceptance, reset to safe proposals or undo |
| p / Enter / Esc | Play selected interval, export or hide |
| x | Cancel the running task |

The command prompt also accepts `:align PATH`, `:reference PATH`, `:shift -400` and `:forced PATH`. Select the spoken language before using forced alignment.

## CLI

```bash
sbake align episode.srt --offset +400ms --dry-run --json
sbake align episode.srt --offset 0 --scale 1.042708333 -o slower.srt
sbake align episode.srt --media episode.mkv --dry-run
sbake align episode.zh.srt --reference episode.en.srt --dry-run
sbake models install qwen3-forced-aligner-0.6b
sbake models verify qwen3-forced-aligner-0.6b
sbake align episode.en.srt --media episode.mkv --mode forced --language en --device cpu --dry-run --json
```

Remove `--dry-run` to export. Positive offsets delay subtitles. Scale applies before offset. The JSON report includes the original and proposed times, warnings, fit when available, word spans for forced alignment, selected intervals and output QA. Unaccepted cues keep their original timestamps. Explicit `--accept-all` includes flagged proposals but cannot bypass structural validation. Export refuses a changed source, a different output extension, an existing destination, invalid intervals and new adjacent overlaps.

Use UTF-8 SRT, WebVTT, ASS, SSA, TTML or DFXP with parseable clock times. Timings are patched in the original file and the result is parsed again. Complex timed markup and unsupported clock expressions can fail validation. Plain text has no timing track. ASS karaoke tags and embedded animation durations are preserved verbatim.

## Choosing a method

- **Auto sync** uses FFmpeg and FFprobe, 20 ms energy frames, a ±60 s offset search and common frame rate ratios for longer inputs. Local searches flag possible cuts. Music and continuous noise can obscure the speech signal. Check the preview before processing a season.
- **Qwen** uses the local Python worker and the standalone aligner. Supported language codes are en, zh, yue, ja, ko, de, es, fr, it, pt and ru. Devices are auto, cpu and cuda. Supply a close transcript in the same language as the recording. Correct large offsets first. The worker groups nearby lines and uses pauses to restrict the search. Token mismatches and weak evidence require review. Scores describe acoustic activity and timing heuristics, without a calibrated probability of correct transcription.
- **Reference** uses bounded monotone dynamic programming over timing, order, digits and question marks. It can skip unmatched lines and propose splits and merges. Grouped matches require review. Comparable cuts and a rough shared timeline work best. It does not translate text or estimate semantic equivalence.

## Workspaces and Agent

Enable **Queue · Auto sync** in desktop translation options or use `:sync on` in Terminal Studio. The workspace stores this preference. Disable it with `:sync off`. Only queued external subtitle sources use this step. An episode needs one matching media file. Uncertain timings stop that episode before translation. The separate aligned source lives under SubBake Output in the season folder. A retry reuses the file only after recomputing and comparing its contents. Opening folders does not run inference.

With an active review, the Studio Agent can call `inspect_alignment` to inspect timing metadata near the current cue and suggest resetting the selection to safe proposals. Confirmation checks the review snapshot and creates one undoable preview action. Export remains a separate user action. The tool has no direct file access.

## Offline verification

The manual local inference workflow runs scripts/ci/check_speech.sh with a synthetic utterance for repeatable ASR and forced alignment checks. Regular tests require no weights.

A CPU smoke test used the [PocketSphinx goforward fixture](https://github.com/cmusphinx/pocketsphinx/blob/master/test/data/goforward.raw) as 16 kHz signed little-endian mono PCM. The sample SHA-256 was `f15c60ec54059d8b66e410d0064945a0b0a04ea56e1ddca1958e493c0cf70e71`. The input cues were “Go forward” at 20–1000 ms and “ten meters.” at 1010–2500 ms.

| Audio | Go | forward | ten | meters |
| --- | --- | --- | --- | --- |
| Original, ms | 480–640 | 640–1200 | 1200–1520 | 1520–2080 |
| With 400 ms silence prefixed, ms | 880–1040 | 1040–1600 | 1600–1920 | 1920–2560 |

The initial CPU run reported 13.9 s including startup. A boundary stress test repeated the recording 18 times, padding successive clips to 3000, 3250, 3500 and 3750 ms in rotation. Each input cue covered 200–1900 ms relative to its clip. Grouping repeated sentences without pause cuts flagged 11 of 18 cues. After splitting at pauses all 18 were accepted. With the final noise gate, maximum deviation relative to the isolated recording was 30 ms at the start and 65 ms at the end. The separate activity-based sync estimated a global delay of 300 ms with a scale of 1.0. These checks measure consistency on one voice. Natural long-form dialogue, other languages, noisy soundtracks and CUDA need separate validation.

To repeat the test with a local copy of the fixture, build the release CLI and run the following command. The script verifies the sample digest and needs no network access.

```bash
python3 scripts/ci/check_alignment.py /path/to/goforward.raw
```
