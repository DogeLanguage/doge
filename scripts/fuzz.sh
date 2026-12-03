#!/usr/bin/env bash
set -euo pipefail

TARGETS="complete parse check format json dson nap"

usage() {
  cat <<EOF
Usage: scripts/fuzz.sh [SECONDS] [TARGET...]

Runs each cargo-fuzz target in fuzz/ for SECONDS (default 60), all of them by
default: $TARGETS

  complete  completion on arbitrary buffers (the lexer's token scan)
  parse     lexer + parser: no panic, diagnostics point into the input
  check     checker: no panic, and a checked program always generates Rust
  format    doge fmt: idempotent, never changes the parsed tree
  json      json.parse in both number modes, round-trips through json.emit
  dson      dson.parse, round-trips through dson.emit
  nap       nap.parse, round-trips through nap.stamp

Needs a nightly toolchain and cargo-fuzz (libFuzzer uses nightly-only sanitizer
flags; the repo itself stays on stable):
  rustup toolchain install nightly
  cargo install cargo-fuzz

The Doge targets are seeded from examples/, the compiler's diagnostic fixtures,
and the parity corpus; the runtime parsers from fuzz/seeds/<target>/. New inputs
collect in fuzz/corpus/<target>/ (gitignored). A crash is saved as
fuzz/artifacts/<target>/crash-*; replay it with
  cargo +nightly fuzz run <target> fuzz/artifacts/<target>/crash-<hash>
Exits 1 if any target crashed.
EOF
}

case "${1:-}" in
  -h | --help)
    usage
    exit 0
    ;;
esac

seconds=60
if [[ "${1:-}" =~ ^[0-9]+$ ]]; then
  seconds=$1
  shift
fi
selected=("$@")
((${#selected[@]})) || read -r -a selected <<<"$TARGETS"

cd "$(dirname "${BASH_SOURCE[0]}")/.."

if ! cargo +nightly --version >/dev/null 2>&1; then
  echo "fuzz: no nightly toolchain; install it with \`rustup toolchain install nightly\`" >&2
  exit 2
fi
if ! cargo +nightly fuzz --version >/dev/null 2>&1; then
  echo "fuzz: cargo-fuzz is missing; install it with \`cargo install cargo-fuzz\`" >&2
  exit 2
fi

seeds() {
  case "$1" in
    complete | parse | check | format)
      echo examples crates/doge-compiler/tests/fixtures crates/dogelang/tests/parity/cases
      ;;
    json | dson | nap) echo "fuzz/seeds/$1" ;;
    *)
      echo "fuzz: unknown target $1 (targets: $TARGETS)" >&2
      exit 2
      ;;
  esac
}

crashed=()
for target in "${selected[@]}"; do
  read -r -a dirs <<<"$(seeds "$target")"
  mkdir -p "fuzz/corpus/$target"
  printf '\n==> fuzz %s for %ss\n' "$target" "$seconds"
  if ! cargo +nightly fuzz run "$target" "fuzz/corpus/$target" "${dirs[@]}" -- \
    -max_total_time="$seconds" -max_len=16384 -rss_limit_mb=4096 -print_final_stats=1; then
    crashed+=("$target")
  fi
done

if ((${#crashed[@]})); then
  echo "fuzz: crashes in ${crashed[*]}; inputs are in fuzz/artifacts/<target>/" >&2
  exit 1
fi
echo "fuzz: no crashes in ${selected[*]} (${seconds}s each)"
