#!/usr/bin/env bash
# Run from the repository with an existing DeepSeek profile. Never overwrite prior data.
set -euo pipefail
if [[ $# != 4 || $1 != --live ]]; then
  echo "Usage: $0 --live CONFIG PROFILE NEW_RESULTS_DIR" >&2
  exit 2
fi
config=$(realpath "$2")
profile=$3
root=$(realpath -m "$4")
cd "$(dirname "$0")/../.."
mkdir "$root"
cargo build --locked -p subbake-adapters --example dialogue_bench
bin="${CARGO_TARGET_DIR:-target}/debug/examples/dialogue_bench"
modes=(economy turbo cinema)
for round in 1 2 3; do
  dir="$root/round$round"
  mkdir "$dir"
  for offset in 0 1 2; do
    mode=${modes[$(((round - 1 + offset) % 3))]}
    "$bin" --live "$config" "$profile" "$mode" "$dir/$mode"
  done
done
echo "Results saved under $root. Run report.py with the corresponding peak/off-peak rate."
