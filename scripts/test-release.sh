#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'USAGE'
Usage: scripts/test-release.sh [-h|--help]

Runs the engine suites against a --release build of doge made the way
`cargo install dogelang` makes it: crates.io ignores the workspace
[profile.release], so every setting it changes is put back to Cargo's default
(integer overflow checks off). Debug test runs cover the checked side; this
covers the build with debug assertions and overflow checks off, where a bug
they would catch surfaces as a wrong answer or a crash instead.

  examples      every examples/*.doge on both engines
  parity        tests/parity cases: stdout, stderr, exit code on both engines
  differential  the CI seeds of the random-program generator
  unit          doge-runtime, doge-interp, doge-compiler unit and property tests

Compiled scripts are always built --release by doge itself; this covers the
compiler and interpreter side.
USAGE
}

case "${1:-}" in
  -h | --help)
    usage
    exit 0
    ;;
  "") ;;
  *)
    usage >&2
    exit 2
    ;;
esac

cd "$(dirname "${BASH_SOURCE[0]}")/.."

# Cargo's defaults for what the workspace [profile.release] sets; a workspace guard keeps the
# two in step. --config reaches only this cargo, never the script builds doge starts.
CARGO_INSTALL_PROFILE=(--config profile.release.overflow-checks=false)

run() {
  printf '\n==> %s\n' "$*"
  "$@"
}

run cargo test --release --locked "${CARGO_INSTALL_PROFILE[@]}" -p dogelang --test examples --test parity --test differential
run cargo test --release --locked "${CARGO_INSTALL_PROFILE[@]}" -p doge-runtime -p doge-interp -p doge-compiler
echo "test-release: all suites passed against a cargo install build"
