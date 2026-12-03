#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'USAGE'
Usage: scripts/differential.sh [--release] [COUNT [START [BATCH]]]

Generates COUNT random Doge programs (seeds START.. , default 2000 from 1000) and
runs each batch of BATCH (default 50) on both engines, compiled and interpreted.
Every diverging batch is logged and the run goes on; the repro of each divergence
(the first diverging seed, rerun alone) is in the log and under
target/tmp/differential/seed-<n>/diff.doge.

  --release   build doge with --release (the interpreter as users run it)

Exits 1 if any batch diverged. CI runs a fixed set of seeds through
`cargo test -p dogelang --test differential`.
USAGE
}

profile=()
if [[ "${1:-}" == "--release" ]]; then
  profile=(--release)
  shift
fi
case "${1:-}" in
  -h | --help)
    usage
    exit 0
    ;;
esac
count=${1:-2000}
start=${2:-1000}
batch=${3:-50}

cd "$(dirname "${BASH_SOURCE[0]}")/.."
log=target/differential.log
mkdir -p target
: >"$log"
cargo test -q --locked "${profile[@]}" -p dogelang --test differential --no-run
diverged=0
end=$((start + count))
for ((from = start; from < end; from += batch)); do
  to=$((from + batch < end ? from + batch : end))
  printf 'seeds %d..%d ' "$from" "$to"
  if DOGE_DIFF_SEEDS="$from..$to" DOGE_DIFF_BATCH="$batch" \
    cargo test -q --locked "${profile[@]}" -p dogelang --test differential \
    -- --exact generated_programs_agree_on_both_engines >>"$log" 2>&1; then
    echo ok
  else
    echo DIVERGED
    diverged=$((diverged + 1))
  fi
done
if ((diverged > 0)); then
  echo "differential: $diverged batch(es) diverged; repros are in $log" >&2
  exit 1
fi
echo "differential: $count programs agree on both engines"
