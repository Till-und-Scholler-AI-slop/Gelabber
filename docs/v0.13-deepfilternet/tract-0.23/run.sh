#!/usr/bin/env bash
# GEL-647: DeepFilterNet3 on the libDF commit and tract version that GEL-28
# measured (../dfn-bench, tract 0.21.4) against those the desktop app uses now
# (dfn-bench, tract 0.23.4), over the same clips on the same machine.
#   ./run.sh <name>    writes results/<name>/
# Needs what ../run.sh needs, without the C compiler. The two builds take
# turns, three times over, so a change in the machine's load meets both.
set -euo pipefail
NAME=${1:?usage: ./run.sh <name of this machine, such as linux-x64>}
HERE=$(cd "$(dirname "$0")" && pwd)
BASE=$(dirname "$HERE")
WORK="$BASE/work"
OUT="$HERE/results/$NAME"
TARGET_DIR=${CARGO_TARGET_DIR:-$WORK/target}
mkdir -p "$OUT"

(cd "$BASE" && ./fetch.sh && npm ci --ignore-scripts --no-audit --no-fund && node mix.mjs)
cargo build --release --locked --manifest-path "$BASE/dfn-bench/Cargo.toml" --target-dir "$TARGET_DIR/old"
cargo build --release --locked --manifest-path "$HERE/dfn-bench/Cargo.toml" --target-dir "$TARGET_DIR/new"

case $(uname -s) in
  Darwin) cpu=$(sysctl -n machdep.cpu.brand_string) cpus=$(sysctl -n hw.ncpu) ;;
  *) cpu=$(grep -m1 'model name' /proc/cpuinfo | cut -d: -f2- | sed 's/^ //') cpus=$(nproc) ;;
esac
{
  echo "date: $(date -u +%Y-%m-%dT%H:%M:%SZ)"
  echo "cpu: $cpu"
  echo "logical cpus: $cpus"
  echo "system: $(uname -srm)"
  echo "node: $(node --version)"
  echo "rustc: $(rustc --version)"
  echo "load average before:$(uptime | sed 's/.*averages*://')"
} > "$OUT/machine.txt"

CLIPS=()
while read -r id; do CLIPS+=("$WORK/clips/$id.wav"); done < <(node -e \
  'for (const c of JSON.parse(require("fs").readFileSync(process.argv[1], "utf8"))) console.log(c.id)' \
  "$WORK/clips/manifest.json")
MODEL="$WORK/src/deepfilternet/models/DeepFilterNet3_onnx.tar.gz"
# The thresholds of desktop/core/src/strong_filter.rs: the full model always.
export DFN_PARAMS=100,-15,35,35
for round in 1 2 3; do
  "$TARGET_DIR/old/release/dfn-bench" "$MODEL" "$WORK/out/tract-old" "${CLIPS[@]}" > "$OUT/cpu-tract-0.21.4-round$round.json"
  "$TARGET_DIR/new/release/dfn-bench-tract-0-23" "$MODEL" "$WORK/out/tract-new" "${CLIPS[@]}" > "$OUT/cpu-tract-0.23.4-round$round.json"
done
echo "load average after:$(uptime | sed 's/.*averages*://')" >> "$OUT/machine.txt"

(cd "$BASE" && node rnnoise-wasm.mjs > /dev/null)
node "$HERE/compare.mjs" "$OUT"
