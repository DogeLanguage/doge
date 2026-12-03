#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'USAGE'
Usage: scripts/bench.sh [--runs N] [--save] [NAME...]

Builds doge with --release, then times every bench/*.doge (or only the NAMEs
given): the compiled binary run directly, and the interpreter (DOGE_INTERP=1),
each the median of N runs (default 5). Prints a table against bench/baseline.tsv;
a ratio above 1.00 is slower than the baseline.

  --runs N   runs per measurement (default 5)
  --save     write the measurements as the new bench/baseline.tsv, headed by
             this machine's CPU, OS, and rustc, for the next comparison

Timings only compare on the same machine: re-measure the baseline (--save on an
unchanged checkout) before comparing on a different one.
USAGE
}

runs=5
save=0
names=()
while (($#)); do
  case "$1" in
    --runs)
      (($# >= 2)) || { usage >&2; exit 2; }
      runs=$2
      shift
      ;;
    --save) save=1 ;;
    -h | --help)
      usage
      exit 0
      ;;
    -*)
      usage >&2
      exit 2
      ;;
    *) names+=("$1") ;;
  esac
  shift
done

cd "$(dirname "${BASH_SOURCE[0]}")/.."
root=$PWD
baseline=bench/baseline.tsv
work=target/bench
mkdir -p "$work/bin"
export DOGE_CACHE_DIR="$root/$work/cache"

cargo build --release --locked -p dogelang
doge=$root/target/release/doge

if ((${#names[@]} == 0)); then
  for file in bench/*.doge; do
    name=${file##*/}
    names+=("${name%.doge}")
  done
fi

# Median wall time of N runs of the command, in milliseconds.
median_ms() {
  local times=() start end
  for ((run = 0; run < runs; run++)); do
    start=$EPOCHREALTIME
    "$@" >/dev/null
    end=$EPOCHREALTIME
    times+=("$(awk -v s="$start" -v e="$end" 'BEGIN { printf "%.1f", (e - s) * 1000 }')")
  done
  printf '%s\n' "${times[@]}" | sort -n | awk '{ v[NR] = $1 } END { print v[int((NR + 1) / 2)] }'
}

baseline_of() {
  [[ -f "$baseline" ]] || return 0
  awk -F'\t' -v name="$1" -v col="$2" '$1 == name { print $col }' "$baseline"
}

ratio() {
  [[ -n "$2" ]] || { echo "-"; return; }
  awk -v now="$1" -v base="$2" 'BEGIN { printf "%.2f", now / base }'
}

results=()
printf '%-14s %10s %10s %6s %10s %10s %6s\n' bench compiled baseline ratio interp baseline ratio
for name in "${names[@]}"; do
  script=$root/bench/$name.doge
  [[ -f "$script" ]] || { echo "bench: no bench/$name.doge" >&2; exit 2; }
  (cd "$work/bin" && "$doge" build "$script" >/dev/null)
  compiled=$(median_ms "$work/bin/$name")
  interp=$(median_ms env DOGE_INTERP=1 "$doge" bark "$script")
  base_compiled=$(baseline_of "$name" 2)
  base_interp=$(baseline_of "$name" 3)
  printf '%-14s %10s %10s %6s %10s %10s %6s\n' "$name" "$compiled" "${base_compiled:--}" \
    "$(ratio "$compiled" "$base_compiled")" "$interp" "${base_interp:--}" \
    "$(ratio "$interp" "$base_interp")"
  results+=("$name"$'\t'"$compiled"$'\t'"$interp")
done

if ((save)); then
  {
    echo "# Median wall ms over $runs runs, measured by scripts/bench.sh --save on $(date -u +%Y-%m-%d)."
    echo "# cpu: $(awk -F': ' '/model name/ { print $2; exit }' /proc/cpuinfo 2>/dev/null || uname -p)"
    echo "# os: $(uname -srm)"
    echo "# rustc: $(rustc -V)"
    printf 'bench\tcompiled_ms\tinterp_ms\n'
    printf '%s\n' "${results[@]}"
  } >"$baseline"
  echo "bench: wrote $baseline"
fi
