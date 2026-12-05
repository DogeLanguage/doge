#!/usr/bin/env bash
set -euo pipefail

STAGES="fmt clippy guards dup doc test optimized fuzz deps release msrv vscode"
FAST_STAGES="fmt clippy guards"

usage() {
  cat <<'EOF'
Usage: scripts/verify.sh [--fast] [--skip STAGE[,STAGE...]] [-h|--help]

Runs every check CI runs, in order, and stops at the first failure:

  fmt     cargo fmt --all --check
  clippy  cargo clippy --workspace --all-targets --locked -- -D warnings
  guards  cargo test -p doge-guards --locked
  dup     npm ci in tools/jscpd, then jscpd --config .jscpd/rust.json
          (Rust code duplication with the pinned jscpd; skipped without npm)
  doc     RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
          --document-private-items
  test    cargo test --workspace --locked --no-fail-fast
  optimized scripts/test-release.sh (the engine suites against a --release build of
          doge made like `cargo install`: debug assertions and overflow checks off)
  fuzz    scripts/fuzz.sh 30 (every fuzz target for 30 s on the nightly
          fuzz/rust-toolchain.toml pins; skipped without that nightly or cargo-fuzz)
  deps    cargo deny --locked check (advisories, licenses, bans, sources per deny.toml;
          skipped without cargo-deny)
  release scripts/package-dry-run.sh (crates.io publish rehearsal, nothing uploaded)
          + actionlint and zizmor on .github (via docker or podman; skipped without one)
  msrv    rustc -V and cargo test --workspace --locked --no-fail-fast on Rust <rust-version>
          (rust-version from Cargo.toml, selected with RUSTUP_TOOLCHAIN so the script
          builds the tests run use it too; CARGO_TARGET_DIR=target/msrv)
  vscode  in editors/vscode: npm ci --ignore-scripts, node --test, vsce package (and
          check it ships dist/THIRD-PARTY-LICENSES); then
          cargo build -p dogelang and the VS Code smoke test under xvfb-run (skipped
          without xvfb-run)

The cargo stages use the Rust release rust-toolchain.toml pins; install it with
`rustup toolchain install`.

Options:
  --fast          run only fmt, clippy, and guards (while iterating)
  --skip a,b      skip the named stages
  -h, --help      show this help
EOF
}

if [[ -t 1 && -z "${NO_COLOR:-}" ]]; then
  BOLD=$'\e[1m' CYAN=$'\e[36m' GREEN=$'\e[32m' YELLOW=$'\e[33m' RED=$'\e[31m' RESET=$'\e[0m'
else
  BOLD='' CYAN='' GREEN='' YELLOW='' RED='' RESET=''
fi

die() {
  printf '%s%sverify: %s%s\n' "$BOLD" "$RED" "$1" "$RESET" >&2
  exit 1
}

selected=" $STAGES "
skipped=" "
warnings=""
skip() {
  local stage
  for stage in ${1//,/ }; do
    [[ " $STAGES " == *" $stage "* ]] || die "unknown stage in --skip: $stage (stages: $STAGES)"
    skipped+="$stage "
  done
}

while (($#)); do
  case "$1" in
    --fast) selected=" $FAST_STAGES " ;;
    --skip)
      (($# >= 2)) || die "--skip needs a comma-separated list of stages"
      skip "$2"
      shift
      ;;
    --skip=*) skip "${1#--skip=}" ;;
    -h | --help)
      usage
      exit 0
      ;;
    *)
      usage >&2
      die "unknown argument: $1"
      ;;
  esac
  shift
done

wanted() {
  [[ "$selected" == *" $1 "* && "$skipped" != *" $1 "* ]]
}

cd "$(dirname "${BASH_SOURCE[0]}")/.."

run() {
  local stage=$1
  shift
  printf '\n%s%s==> %s%s  %s\n' "$BOLD" "$CYAN" "$stage" "$RESET" "$*"
  "$@" || die "$stage failed; fix it, then rerun scripts/verify.sh"
}

rust_version() {
  awk -F'"' '/^\[workspace\.package\]/{in_section=1; next} /^\[/{in_section=0} in_section && /^rust-version[ =]/{print $2; exit}' Cargo.toml
}

msrv_check() {
  local msrv
  msrv=$(rust_version)
  [[ -n "$msrv" ]] || die "msrv: no rust-version in Cargo.toml [workspace.package]"
  local toolchains
  toolchains=$(rustup toolchain list 2>/dev/null || true)
  grep -q "^$msrv[-. ]" <<<"$toolchains" ||
    die "msrv: Rust $msrv is not installed; install it with \`rustup toolchain install $msrv\` or pass --skip msrv"
  run msrv env RUSTUP_TOOLCHAIN="$msrv" rustc -V
  run msrv env RUSTUP_TOOLCHAIN="$msrv" CARGO_TARGET_DIR=target/msrv cargo test --workspace --locked --no-fail-fast
}

release_checks() {
  run release scripts/package-dry-run.sh
  if ! command -v docker >/dev/null; then
    if ! command -v podman >/dev/null; then
      warnings+="release: actionlint and zizmor skipped (install docker or podman to lint .github; CI runs them)"$'\n'
      return
    fi
    docker() { podman "$@"; }
  fi
  run release docker run --rm -v "$PWD":/repo:Z -w /repo docker.io/rhysd/actionlint:1.7.12@sha256:b1934ee5f1c509618f2508e6eb47ee0d3520686341fec936f3b79331f9315667 -color
  run release docker run --rm -v "$PWD":/repo:Z -w /repo ghcr.io/zizmorcore/zizmor:1.33.1@sha256:ecd3ffe6158de1322e05a044ed43749bee12b1dccb7e1a7859bc6ac4b2a1c516 --offline --no-progress .
}

duplication_check() {
  if ! command -v npm >/dev/null; then
    warnings+="dup: jscpd skipped, install Node.js 22 (https://nodejs.org) to check Rust duplication (CI runs it)"$'\n'
    return
  fi
  run dup npm ci --ignore-scripts --no-audit --no-fund --prefix tools/jscpd
  run dup tools/jscpd/node_modules/.bin/jscpd --config .jscpd/rust.json
}

dependency_check() {
  if ! command -v cargo-deny >/dev/null; then
    warnings+="deps: cargo-deny skipped, install it with \`cargo install --locked cargo-deny@0.22.2\` (CI runs it)"$'\n'
    return
  fi
  run deps cargo deny --locked check
}

toolchain_channel() {
  awk -F'"' '/^\[toolchain\]/{in_section=1; next} /^\[/{in_section=0} in_section && /^channel[ =]/{print $2; exit}' "$1"
}

installed_toolchain() {
  rustup toolchain list 2>/dev/null | grep -q "^$1[-. ]"
}

toolchain_check() {
  command -v rustup >/dev/null || return 0
  local channel
  channel=$(toolchain_channel rust-toolchain.toml)
  installed_toolchain "$channel" ||
    die "Rust $channel (rust-toolchain.toml) is not installed; install it with \`rustup toolchain install\`"
}

fuzz_check() {
  local nightly
  nightly=$(toolchain_channel fuzz/rust-toolchain.toml)
  if ! installed_toolchain "$nightly" || ! cargo "+$nightly" fuzz --version >/dev/null 2>&1; then
    warnings+="fuzz: skipped, needs Rust $nightly and cargo-fuzz (see scripts/fuzz.sh --help; CI runs it)"$'\n'
    return
  fi
  run fuzz scripts/fuzz.sh 30
}

vscode_checks() {
  command -v node >/dev/null ||
    die "vscode: node is not installed; install Node.js 22 (https://nodejs.org) or pass --skip vscode"
  (
    cd editors/vscode
    run vscode npm ci --ignore-scripts --no-audit --no-fund
    run vscode node --test
    run vscode node_modules/.bin/vsce package --no-dependencies --out doge-vscode.vsix
    run vscode bash -c "unzip -l doge-vscode.vsix | grep -F extension/dist/THIRD-PARTY-LICENSES"
  )
  if ! command -v xvfb-run >/dev/null; then
    warnings+="vscode: smoke test skipped, install xvfb-run (xvfb) to run it (CI runs it)"$'\n'
    return
  fi
  run vscode cargo build --locked -p dogelang
  cd editors/vscode
  run vscode npm run bundle
  run vscode xvfb-run -a npm run smoke
}

toolchain_check
wanted fmt && run fmt cargo fmt --all --check
wanted clippy && run clippy cargo clippy --workspace --all-targets --locked -- -D warnings
wanted guards && run guards cargo test -p doge-guards --locked
wanted dup && duplication_check
wanted doc && run doc env RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked --document-private-items
wanted test && run test cargo test --workspace --locked --no-fail-fast
wanted optimized && run optimized scripts/test-release.sh
wanted fuzz && fuzz_check
wanted deps && dependency_check
wanted release && release_checks
wanted msrv && msrv_check
wanted vscode && vscode_checks

printf '\n%s%sverify: all selected stages passed%s\n' "$BOLD" "$GREEN" "$RESET"
[[ -z "$warnings" ]] || printf '%s%s%s' "$YELLOW" "$warnings" "$RESET"
