#!/usr/bin/env bash
set -euo pipefail

TARGETS="complete parse check format json dson nap"
CARGO_FUZZ_VERSION="0.13.2"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

toolchain() {
  awk -F'"' '/^\[toolchain\]/{in_section=1; next} /^\[/{in_section=0} in_section && /^channel[ =]/{print $2; exit}' \
    "$ROOT/fuzz/rust-toolchain.toml"
}

usage() {
  cat <<EOF
Usage: scripts/fuzz.sh [--minimize] [SECONDS] [TARGET...]

Runs each cargo-fuzz target in fuzz/ for SECONDS (default 60), all of them by
default: $TARGETS

  complete  completion on arbitrary buffers (the lexer's token scan)
  parse     lexer + parser: no panic, diagnostics point into the input
  check     checker: no panic, and a checked program always generates Rust
  format    doge fmt: idempotent, never changes the parsed tree
  json      json.parse in both number modes, round-trips through json.emit
  dson      dson.parse, round-trips through dson.emit
  nap       nap.parse, round-trips through nap.stamp

  --minimize  after a target runs clean, shrink its corpus to the smallest set
              of inputs with the same coverage (cargo fuzz cmin), so a corpus
              kept between runs does not grow without bound

Needs the nightly Rust that fuzz/rust-toolchain.toml pins (libFuzzer uses
nightly-only sanitizer flags; the repo itself stays on stable) and cargo-fuzz:
  rustup toolchain install $(toolchain) --profile minimal
  cargo install --locked cargo-fuzz@$CARGO_FUZZ_VERSION

The Doge targets are seeded from examples/, the compiler's diagnostic fixtures,
and the parity corpus; the runtime parsers from fuzz/seeds/<target>/. New inputs
collect in fuzz/corpus/<target>/ (gitignored). A crash is saved as
fuzz/artifacts/<target>/crash-*; replay it with
  cargo +$(toolchain) fuzz run <target> fuzz/artifacts/<target>/crash-<hash>
Exits 1 if any target crashed, 2 if the toolchain or cargo-fuzz is missing or
fuzz/Cargo.lock is stale.
EOF
}

case "${1:-}" in
  -h | --help)
    usage
    exit 0
    ;;
esac

minimize=0
if [[ "${1:-}" == "--minimize" ]]; then
  minimize=1
  shift
fi
seconds=60
if [[ "${1:-}" =~ ^[0-9]+$ ]]; then
  seconds=$1
  shift
fi
selected=("$@")
((${#selected[@]})) || read -r -a selected <<<"$TARGETS"

cd "$ROOT"
nightly=$(toolchain)
[[ -n "$nightly" ]] || { echo "fuzz: fuzz/rust-toolchain.toml names no channel" >&2; exit 2; }

if ! cargo "+$nightly" --version >/dev/null 2>&1; then
  echo "fuzz: Rust $nightly is not installed; install it with \`rustup toolchain install $nightly --profile minimal\`" >&2
  exit 2
fi
if ! cargo "+$nightly" fuzz --version >/dev/null 2>&1; then
  echo "fuzz: cargo-fuzz is missing; install it with \`cargo install --locked cargo-fuzz@$CARGO_FUZZ_VERSION\`" >&2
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

# cargo fuzz has no --locked: resolve once with it, so a stale fuzz/Cargo.lock fails here instead
# of being silently re-resolved to versions the shipped Cargo.lock does not pin.
if ! cargo "+$nightly" metadata --locked --format-version 1 --manifest-path fuzz/Cargo.toml >/dev/null; then
  echo "fuzz: fuzz/Cargo.lock is out of date; sync it with Cargo.lock (cargo test -p doge-guards --test workspace says how)" >&2
  exit 2
fi

# A prebuilt cargo-fuzz (the one CI installs is a musl build) defaults to the target it was built
# for, which the nightly may not have; build for the nightly's own host instead.
host=$(rustc "+$nightly" -vV | sed -n 's/^host: //p')

crashed=()
for target in "${selected[@]}"; do
  read -r -a dirs <<<"$(seeds "$target")"
  mkdir -p "fuzz/corpus/$target"
  printf '\n==> fuzz %s for %ss\n' "$target" "$seconds"
  if ! cargo "+$nightly" fuzz run --target "$host" "$target" "fuzz/corpus/$target" "${dirs[@]}" -- \
    -max_total_time="$seconds" -max_len=16384 -rss_limit_mb=4096 -print_final_stats=1; then
    crashed+=("$target")
  elif ((minimize)); then
    cargo "+$nightly" fuzz cmin --target "$host" "$target" "fuzz/corpus/$target"
  fi
done

if ((${#crashed[@]})); then
  echo "fuzz: crashes in ${crashed[*]}; inputs are in fuzz/artifacts/<target>/" >&2
  exit 1
fi
echo "fuzz: no crashes in ${selected[*]} (${seconds}s each)"
