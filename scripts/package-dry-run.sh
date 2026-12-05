#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'EOF'
Usage: scripts/package-dry-run.sh [-h|--help]

Simulates the crates.io publish of every public crate without uploading anything:

  1. copies the current files (tracked + untracked, not ignored) into a temp dir;
  2. there, sets the workspace version and the internal [workspace.dependencies]
     versions to an exact, unpublished pre-release (=<version>-dryrun.0) and updates the
     lockfile for workspace members only;
  3. runs cargo package --workspace --locked, excluding every publish = false crate,
     so each packaged crate is built against the other packaged crates.

The real checkout is never modified. Build output goes to target/package-dryrun.
EOF
}

case "${1:-}" in
  "") ;;
  -h | --help)
    usage
    exit 0
    ;;
  *)
    usage >&2
    exit 2
    ;;
esac

die() {
  printf 'package-dry-run: %s\n' "$1" >&2
  exit 1
}

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
cd "$root"

workspace_version() {
  awk -F'"' '/^\[workspace\.package\]/{in_section=1; next} /^\[/{in_section=0} in_section && /^version[ =]/{print $2; exit}' "$1"
}

version=$(workspace_version Cargo.toml)
[[ -n "$version" ]] || die "no version in Cargo.toml [workspace.package]"
base=${version%%+*}
if [[ "$base" == *-* ]]; then
  dryrun="$base.dryrun.0"
else
  dryrun="$base-dryrun.0"
fi

crate_names=""
excludes=()
published=""
for manifest in crates/*/Cargo.toml; do
  name=$(awk -F'"' '/^\[package\]/{p=1; next} /^\[/{p=0} p && /^name[ =]/{print $2; exit}' "$manifest")
  [[ -n "$name" ]] || die "$manifest has no [package] name"
  crate_names+="$name "
  if awk '/^\[package\]/{p=1; next} /^\[/{p=0} p && /^publish[ =]+false/{found=1} END{exit !found}' "$manifest"; then
    excludes+=(--exclude "$name")
  else
    published+="$name "
  fi
done

work=$(mktemp -d "${TMPDIR:-/tmp}/doge-package-dryrun.XXXXXX")
trap 'rm -rf "$work"' EXIT
copy="$work/repo"
file_list="$work/files"
mkdir "$copy"
git ls-files -z --cached --others --exclude-standard |
  while IFS= read -r -d '' file; do
    if [[ -e "$file" ]]; then
      printf '%s\0' "$file"
    fi
  done >"$file_list"
tar --null -T "$file_list" -cf - | tar -xf - -C "$copy"

awk -v dryrun="$dryrun" '
  /^\[/ { section = $0 }
  section == "[workspace.package]" && /^version[ =]/ { $0 = "version = \"" dryrun "\"" }
  section == "[workspace.dependencies]" && /path *=/ { sub(/version *= *"[^"]*"/, "version = \"=" dryrun "\"") }
  { print }
' Cargo.toml >"$copy/Cargo.toml"
[[ "$(workspace_version "$copy/Cargo.toml")" == "$dryrun" ]] ||
  die "rewriting the workspace version to $dryrun failed"

target="$root/target/package-dryrun"
cargo_home="${CARGO_HOME:-$HOME/.cargo}"
# Same name+version is treated as immutable: cargo reuses an earlier unpacked copy and its build
# artifacts, so drop both or a rerun would verify stale sources.
rm -rf "$target/package" "$target"/debug/.fingerprint/doge* "$target"/debug/build/doge* \
  "$target"/debug/deps/*doge* "$target"/debug/incremental/doge*
for name in $crate_names; do
  rm -rf "$cargo_home"/registry/src/*/"$name-$dryrun"
done

# An exact `=` requirement: a caret one would let the resolver pick a published release above the
# pre-release, silently verifying against crates.io again.
cd "$copy"
printf 'package-dry-run: packaging %s as %s\n' "$published" "$dryrun"
cargo update --workspace --offline 2>/dev/null || cargo update --workspace
CARGO_TARGET_DIR="$target" cargo package --workspace --locked ${excludes[@]+"${excludes[@]}"}

for name in $published; do
  [[ -f "$target/package/$name-$dryrun.crate" ]] ||
    die "$name was not packaged as $dryrun, so the dry run would have checked against crates.io copies"
  contents=$(tar -tzf "$target/package/$name-$dryrun.crate")
  grep -qx "$name-$dryrun/LICENSE" <<<"$contents" ||
    die "$name's package has no LICENSE; copy the root LICENSE into its crate folder"
  ! grep -Eq "^$name-$dryrun/(AGENTS|CLAUDE)\.md$" <<<"$contents" ||
    die "$name's package ships agent instructions; add them to its [package] exclude"
  lock="$target/package/$name-$dryrun/Cargo.lock"
  [[ -f "$lock" ]] || continue
  for internal in $crate_names; do
    stale=$(awk -v name="$internal" -v dryrun="$dryrun" '
      $0 == "name = \"" name "\"" { getline; if ($0 != "version = \"" dryrun "\"") print $0 }
    ' "$lock")
    [[ -z "$stale" ]] ||
      die "$name's packaged Cargo.lock pins $internal at ${stale#version = } instead of $dryrun"
  done
done
printf 'package-dry-run: every public crate packaged and verified against the others as %s\n' "$dryrun"
