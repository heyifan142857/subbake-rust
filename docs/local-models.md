# Local inference experiments

The CPU smoke test used Python 3.12.16, torch and torchaudio 2.10.0+cpu,
transformers 4.57.6 and qwen-asr 0.0.6. The [official implementation](https://github.com/QwenLM/Qwen3-ASR)
loaded Qwen3-ASR-0.6B and Qwen3-ForcedAligner-0.6B offline. A short English
espeak-ng waveform yielded 10 timed words ending at 3.36 s. It transcribed
SubBake as Submake. This checks inference and timestamp delivery only.

Qwen3-ASR-1.7B uses BF16 on CPU to reduce memory consumption. With the
0.6B aligner, the same English sample took 13.74 s through the CLI and
ended at 3.36 s with no timing fallback. It returned “SubMake” for “SubBake”.
A separate Python probe peaked at 6,380,056 KiB RSS. CUDA was unavailable.

## Translation gate

Run `python3 scripts/models/benchmark_mt.py /path/to/llama-server /path/to/model.gguf results.jsonl`
with [Tencent Hy-MT2-1.8B Q4_K_M](https://huggingface.co/tencent/Hy-MT2-1.8B-GGUF/tree/main).
The CPU run used a loopback server, 20 templates and five locations per
direction. Reference strings are synthetic. Similarity measures character
sequence overlap, not human judgment.

| Pair | Nonempty / 100 | Tags and line breaks intact | Exact location | Mean similarity |
| --- | ---: | ---: | ---: | ---: |
| EN to ZH | 100 | 100 | 100 | .780 |
| JA to ZH | 100 | 96 | 96 | .748 |
| ZH to EN | 100 | 100 | 78 | .838 |

Startup took 0.92 s and the first request 0.48 s. 2631 completion tokens
in 73.59 s yielded 35.8 tokens/s or 245 cues/minute. Peak server RSS
was 2,215,736 KiB and CPU time 392.34 s. No GPU measurements were made.
The caller assigned the IDs. Four structural failures block release.
Before enabling this backend, protect layout outside inference, rerun
the gate and evaluate real dialogue against independent references.

Run `python3 scripts/models/score_mt.py target/debug/sbake results.jsonl`
for deterministic formatting checks and reference comparisons. Standalone
QA returned zero errors and warnings for all three sets. The respective
chrF scores were 0.498, 0.441 and 0.721. Each comparison produced 10 major
and 10 minor mechanical findings. The synthetic references omit ASS wrappers
added at benchmark time. Use the direct tag comparison for preservation.

## Chunk boundary regression

A 96 s, 16 kHz mono test placed sixteen espeak-ng announcements 6 s
apart, with the final one starting at 90 s. The fixed cut dropped the
article at the start of the last announcement. After moving the boundary
into a nearby pause and checking token ownership, concatenated output
matched all sixteen input sentences in order. CPU inference took 33.4 s.
The final SRT contained 19 cues and QA reported zero errors and 16 warnings.
Some short words still form separate cues. This test covers one synthetic
English track, with no music, crosstalk or speaker changes.

### Silence-aware regression

The v6 worker splits sustained near-silence before forced alignment and
preserves absolute offsets. The segmenter also recognizes sentence endings
with trailing spaces. On the same 96 s English waveform, Qwen 0.6B on CPU
returned 32 sentence cues for the 16 announcements in 26.2 s, with zero
fallbacks, QA errors or warnings. Music and overlapping dialogue still
need separate evaluation.

## Protected Hy-MT2 rerun

Build the layout probe with `cargo build --locked -p subbake-app --example layout_probe`.
Append `--layout target/debug/examples/layout_probe` to the benchmark command.
Repeat with `--dialogue` and a separate output path for the eight-cue
Duck and Cover fixture. The Rust probe keeps ASS overrides, HTML tags and
line breaks out of inference and rejects missing spans or new tags.

All 300 synthetic cues retained their layout and IDs with no empty output.
CPU measurements were 0.62 s startup, 76.20 s inference, 2,324 generated
tokens (30.5 tokens/s, 236 cues/min), 397.62 CPU seconds and 2,197,812 KiB
peak RSS. Terminology matches were 100/100, 96/100 and 78/100 respectively.
QA found no warnings or errors. The three chrF scores were 0.470, 0.433 and
0.720. The separate film check exposed a serious mistranslation of
“Duck and cover!” as “卧底并隐蔽！” and broken syntax across lines.
The local translation backend remains disabled. Future evaluation should
preserve sentence context across styled spans and test independent dialogue
references before enabling it.
