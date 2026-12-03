#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'USAGE'
Usage: scripts/coverage.sh [--html] [-h|--help]

Runs the workspace tests under cargo-llvm-cov and prints line coverage per crate
(the full per-file table is in target/coverage/summary.txt). Both engines count:
the interpreter runs in-process of the instrumented doge binary, and compiled
scripts inherit the instrumentation flags through doge's cargo build.

  --html   also write an HTML report to target/coverage/html/

Needs cargo-llvm-cov and the llvm-tools component; without them it says so and
exits 0, so it is safe to call from other scripts:
  rustup component add llvm-tools-preview
  cargo install cargo-llvm-cov
USAGE
}

html=0
case "${1:-}" in
  -h | --help)
    usage
    exit 0
    ;;
  --html) html=1 ;;
  "") ;;
  *)
    usage >&2
    exit 2
    ;;
esac

if ! cargo llvm-cov --version >/dev/null 2>&1; then
  echo "coverage: skipped, cargo-llvm-cov is not installed (cargo install cargo-llvm-cov; rustup component add llvm-tools-preview)"
  exit 0
fi

cd "$(dirname "${BASH_SOURCE[0]}")/.."
out=target/coverage
mkdir -p "$out"

cargo llvm-cov clean --workspace
cargo llvm-cov --workspace --locked --no-report
cargo llvm-cov report --summary-only >"$out/summary.txt"
if ((html)); then
  cargo llvm-cov report --html --output-dir "$out"
fi

awk '
  $1 ~ /^(crates\/)?[^\/]+\/src\// {
    split($1, parts, "/")
    name = parts[1] == "crates" ? parts[2] : parts[1]
    lines[name] += $8
    missed[name] += $9
  }
  $1 == "TOTAL" { total = $8; total_missed = $9 }
  END {
    printf "%-16s %8s %8s %8s\n", "crate", "lines", "missed", "cover"
    for (name in lines) {
      printf "%-16s %8d %8d %7.2f%%\n", name, lines[name], missed[name],
        lines[name] ? 100 * (lines[name] - missed[name]) / lines[name] : 0
    }
    if (total) {
      printf "%-16s %8d %8d %7.2f%%\n", "TOTAL", total, total_missed,
        100 * (total - total_missed) / total
    }
  }
' "$out/summary.txt" | { read -r header; echo "$header"; sort; }
