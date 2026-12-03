#!/usr/bin/env bash
set -euo pipefail

STAGES="fmt clippy guards dup doc test release msrv vscode"
FAST_STAGES="fmt clippy guards"

usage() {
  cat <<'EOF'
Usage: scripts/verify.sh [--fast] [--skip STAGE[,STAGE...]] [-h|--help]

Runs every check CI runs, in order, and stops at the first failure:

  fmt     cargo fmt --all --check
  clippy  cargo clippy --workspace --all-targets --locked -- -D warnings
  guards  cargo test -p doge-guards --locked
  dup     npx --yes jscpd@4.3.0 --config .jscpd/rust.json
          (Rust code duplication; skipped without npx)
  doc     RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
          --document-private-items
  test    cargo test --workspace --locked
  release scripts/package-dry-run.sh (crates.io publish rehearsal, nothing uploaded)
          + actionlint on .github/workflows (via docker or podman; skipped without one)
  msrv    rustc -V and cargo test --workspace --locked on Rust <rust-version>
          (rust-version from Cargo.toml, selected with RUSTUP_TOOLCHAIN so the script
          builds the tests run use it too; CARGO_TARGET_DIR=target/msrv)
  vscode  node --test   (in editors/vscode)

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
  "$@" || die "$stage failed — fix it, then rerun scripts/verify.sh"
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
    die "msrv: Rust $msrv is not installed — install it with \`rustup toolchain install $msrv\` or pass --skip msrv"
  run msrv env RUSTUP_TOOLCHAIN="$msrv" rustc -V
  run msrv env RUSTUP_TOOLCHAIN="$msrv" CARGO_TARGET_DIR=target/msrv cargo test --workspace --locked
}

release_checks() {
  run release scripts/package-dry-run.sh
  if ! command -v docker >/dev/null; then
    if ! command -v podman >/dev/null; then
      warnings+="release: actionlint skipped — install docker or podman to lint .github/workflows (CI runs it)"$'\n'
      return
    fi
    docker() { podman "$@"; }
  fi
  run release docker run --rm -v "$PWD":/repo:Z -w /repo docker.io/rhysd/actionlint:1.7.12 -color
}

duplication_check() {
  if ! command -v npx >/dev/null; then
    warnings+="dup: jscpd skipped, install Node.js 22 (https://nodejs.org) to check Rust duplication (CI runs it)"$'\n'
    return
  fi
  run dup npx --yes jscpd@4.3.0 --config .jscpd/rust.json
}

vscode_tests() {
  command -v node >/dev/null ||
    die "vscode: node is not installed — install Node.js 22 (https://nodejs.org) or pass --skip vscode"
  cd editors/vscode
  run vscode node --test
}

wanted fmt && run fmt cargo fmt --all --check
wanted clippy && run clippy cargo clippy --workspace --all-targets --locked -- -D warnings
wanted guards && run guards cargo test -p doge-guards --locked
wanted dup && duplication_check
wanted doc && run doc env RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked --document-private-items
wanted test && run test cargo test --workspace --locked
wanted release && release_checks
wanted msrv && msrv_check
wanted vscode && (vscode_tests)

printf '\n%s%sverify: all selected stages passed%s\n' "$BOLD" "$GREEN" "$RESET"
[[ -z "$warnings" ]] || printf '%s%s%s' "$YELLOW" "$warnings" "$RESET"
