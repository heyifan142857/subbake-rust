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
printf '1\n00:00:00,000 --> 00:00:02,000\nThe next stop is the station.\n\n2\n00:00:02,000 --> 00:00:05,000\nPlease take all your belongings.\n' > reference.srt
"$binary" align reference.srt --media sample.wav --mode forced --language en --device "$DEVICE" --dry-run --json > alignment.json
python3 - <<'PY'
import json
with open("alignment.json") as stream:
    words = json.load(stream)["preview"]["words"]
assert len(words) == 2 and all(words)
assert words[0][-1]["timing"]["end_ms"] <= words[1][0]["timing"]["start_ms"]
PY
