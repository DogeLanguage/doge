#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'USAGE'
Usage: scripts/test-release.sh [-h|--help]

Runs the engine suites against a --release build of doge, the way users run the
interpreter (`doge repl`, `doge test`, DOGE_INTERP): release turns off debug
assertions and integer overflow checks, so a bug they would catch in a debug
test run surfaces here as a wrong answer or a crash instead.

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

run() {
  printf '\n==> %s\n' "$*"
  "$@"
}

run cargo test --release --locked -p dogelang --test examples --test parity --test differential
run cargo test --release --locked -p doge-runtime -p doge-interp -p doge-compiler
echo "test-release: all suites passed against a release build"
