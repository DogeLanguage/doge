#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'USAGE'
Usage: scripts/bench.sh [--runs N] [--save | --save-all] [NAME...]

Builds doge with --release, then times every bench/*.doge (or only the NAMEs
given): the compiled binary run directly, and the interpreter (DOGE_INTERP=1),
each the median of N runs (default 5). Prints a table against bench/baseline.tsv;
a ratio above 1.00 is slower than the baseline.

  --runs N    runs per measurement (default 5)
  --save      write measurements to bench/baseline.tsv for the next
              comparison, keeping its header and every row not measured. With
              NAMEs it updates (or adds) those rows; without, it measures and
              adds only the benches the file has no row for. It refuses when
              the header names another CPU or rustc, since the rows would then
              not compare. Without a baseline file it writes a new one.
  --save-all  measure every bench and rewrite the whole file, headed by this
              machine's CPU, OS, and rustc.

Each saved row records its run count and the date it was measured. Timings only
compare on the same machine: re-measure the baseline (--save-all on an
unchanged checkout) before comparing on a different one.
USAGE
}

runs=5
save=0
all=0
names=()
while (($#)); do
  case "$1" in
    --runs)
      (($# >= 2)) || { usage >&2; exit 2; }
      runs=$2
      shift
      ;;
    --save) save=1 ;;
    --save-all)
      save=1
      all=1
      ;;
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

if ((all)) && ((${#names[@]})); then
  echo "bench: --save-all measures every bench; use --save to update only NAMEs" >&2
  exit 2
fi

cd "$(dirname "${BASH_SOURCE[0]}")/.."
root=$PWD
baseline=bench/baseline.tsv
work=target/bench
mkdir -p "$work/bin"
export DOGE_CACHE_DIR="$root/$work/cache"

machine_header() {
  echo "# cpu: $(awk -F': ' '/model name/ { print $2; exit }' /proc/cpuinfo 2>/dev/null || uname -p)"
  echo "# os: $(uname -srm)"
  echo "# rustc: $(rustc -V)"
}

# The header line of `baseline` starting with `# <key>:`.
header_of() {
  grep -m1 "^# $1:" "$baseline" || true
}

baseline_of() {
  [[ -f "$baseline" ]] || return 0
  awk -F'\t' -v name="$1" -v col="$2" '$1 == name { print $col }' "$baseline"
}

columns=$'bench\tcompiled_ms\tinterp_ms\truns\tdate'
merge=0
if ((save)) && ! ((all)) && [[ -f "$baseline" ]]; then
  merge=1
  for key in cpu rustc; do
    if [[ "$(header_of "$key")" != "$(machine_header | grep "^# $key:")" ]]; then
      echo "bench: $baseline was measured with another $key; re-measure every row with --save-all" >&2
      exit 2
    fi
  done
fi

if ((${#names[@]} == 0)); then
  for file in bench/*.doge; do
    name=${file##*/}
    name=${name%.doge}
    if ((merge)) && [[ -n "$(baseline_of "$name" 1)" ]]; then
      continue
    fi
    names+=("$name")
  done
  if ((${#names[@]} == 0)); then
    echo "bench: every bench has a row in $baseline; name the benches to re-measure, or use --save-all"
    exit 0
  fi
fi

cargo build --release --locked -p dogelang
doge=$root/target/release/doge
today=$(date -u +%Y-%m-%d)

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
  results+=("$name"$'\t'"$compiled"$'\t'"$interp"$'\t'"$runs"$'\t'"$today")
done

if ((merge)); then
  kept=$(awk -F'\t' -v names=" ${names[*]} " '/^#/ || $1 == "bench" { next } index(names, " " $1 " ") == 0' "$baseline")
  {
    grep '^#' "$baseline"
    echo "$columns"
    { [[ -z "$kept" ]] || echo "$kept"; printf '%s\n' "${results[@]}"; } | sort
  } >"$baseline.new"
  mv "$baseline.new" "$baseline"
  echo "bench: saved ${names[*]} in $baseline"
elif ((save)); then
  {
    echo "# Median wall ms of each row's runs, measured by scripts/bench.sh --save."
    machine_header
    echo "$columns"
    printf '%s\n' "${results[@]}" | sort
  } >"$baseline"
  echo "bench: wrote $baseline"
fi
