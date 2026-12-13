#!/usr/bin/env bash
set -euo pipefail
binary="$PWD/target/debug/sbake"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
cd "$work"
export HF_HUB_OFFLINE=1
"$binary" models verify "$MODEL"
"$binary" models verify qwen3-forced-aligner-0.6b
espeak-ng -w sample.wav 'The next stop is the station. Please take all your belongings.'
"$binary" transcribe sample.wav --language en --model "$MODEL" --device "$DEVICE" \
    --runtime-dir "$work/runtime" -o result.srt 2>&1 | tee report
grep -Fq 'Timing: 0 segment fallback' report
grep -qi 'station' result.srt
grep -qi 'belongings' result.srt
