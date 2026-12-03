# Contributing to Doge

Thanks for helping. This page is the human entry point; the rules themselves live in
[AGENTS.md](AGENTS.md), which every contributor follows, person or coding agent. Read its hard
rules and crate map before your first change.

## Before you start

- **Bugs:** open a [bug report](https://github.com/DogeLanguage/doge/issues/new/choose) with the
  doge version, your OS, and the smallest script that shows it.
- **Language changes** (new syntax, keywords, or semantics): open a feature request first and
  wait for a decision. Doge's surface is designed deliberately; a pull request that invents
  language is not merged as is.
- **Security problems:** never in a public issue. See [SECURITY.md](SECURITY.md).

## Setting up

- [rustup](https://rustup.rs). The repo pins an exact Rust release in `rust-toolchain.toml`;
  install it with `rustup toolchain install` in the checkout. The `msrv` check also needs the
  minimum supported Rust: `rustup toolchain install 1.86`.
- Node.js 22, for the duplication check and the VS Code extension tests.
- Optional, for the checks CI runs that `scripts/verify.sh` skips without them:
  [cargo-deny](https://github.com/EmbarkStudios/cargo-deny)
  (`cargo install --locked cargo-deny`), Docker or Podman (actionlint and zizmor on the
  workflows), and for the fuzz stage the nightly in `fuzz/rust-toolchain.toml` plus
  [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) (`scripts/fuzz.sh --help` has both commands).
- Longer runs CI does nightly: `scripts/fuzz.sh` (default 60 s per target),
  `scripts/differential.sh` (thousands of generated programs on both engines), and
  `scripts/coverage.sh`.

## Making a change

1. Branch from `main`; `main` only takes merges through pull requests.
2. Make the change, with tests: unit tests next to the code, and an `examples/*.doge` program with
   its `.out` for anything a Doge program can observe.
3. Run `scripts/verify.sh --fast` while iterating and `scripts/verify.sh` before you push. It runs
   everything CI runs, in the same order.
4. Add a line under `## [Unreleased]` in [CHANGELOG.md](CHANGELOG.md) for anything a user can
   notice, marking a breaking change with **Breaking:** and what to do instead.
5. Open a pull request and fill in its checklist.

A change is done when `scripts/verify.sh` is green, `docs/` matches the code (the spec in `docs/`
is authoritative), every new language feature has an example, and new error messages follow
[docs/ERRORS.md](docs/ERRORS.md). The full definition of done is in [AGENTS.md](AGENTS.md).

## Code of conduct

Everyone taking part follows the [code of conduct](CODE_OF_CONDUCT.md).

## Releasing

Maintainers only. A release is an annotated tag `vX.Y.Z` on `main`; the
[release workflow](.github/workflows/release.yml) does everything else.

1. On a branch: set `version` in `[workspace.package]` and the internal `[workspace.dependencies]`
   in `Cargo.toml`, rename `## [Unreleased]` in `CHANGELOG.md` to `## [X.Y.Z] - YYYY-MM-DD` above
   a fresh empty `## [Unreleased]`, and update the compare links at the bottom. Merge it.
2. Tag the merge commit on `main` and push the tag:
   `git tag -a vX.Y.Z -m vX.Y.Z && git push origin vX.Y.Z`.
3. The workflow checks the tag, runs CI, drafts the GitHub release, builds and attests every
   target, publishes the crates to crates.io (skipping any already there), uploads the archives and
   `SHA256SUMS`, and publishes the release. The `publish to crates.io` job waits for approval if
   the `release` environment requires it.
4. Fill in [.github/release-notes-template.md](.github/release-notes-template.md) from the
   changelog section and paste it into the release.

If a run fails, see the recovery rules in [AGENTS.md](AGENTS.md#releases): rerun failed jobs for
a transient failure; re-tag the same version only while none of its crates is on crates.io,
otherwise release the next patch version.

### One-time setup

The release workflow publishes with crates.io
[trusted publishing](https://crates.io/docs/trusted-publishing): no long-lived token is stored.

1. **Repository environment:** in Settings, Environments, create `release`. Optionally add
   yourself as a required reviewer so every crates.io publish waits for a click, and limit its
   deployment tags to `v*`.
2. **crates.io:** for each of `doge-runtime`, `doge-compiler`, `doge-interp`, `doge-lsp`, and
   `dogelang`, open the crate's Settings, Trusted Publishing, and add a GitHub publisher with
   owner `DogeLanguage`, repository `doge`, workflow filename `release.yml`, and environment
   `release`. A new crate must be published once by hand with a token before this is possible.
3. **Old token:** after the first release through trusted publishing, delete the
   `CARGO_REGISTRY_TOKEN` repository secret and revoke the token on crates.io.
4. **Security:** in Settings, Security, enable private vulnerability reporting (SECURITY.md
   relies on it), Dependabot alerts, and Dependabot security updates.
5. **Branch protection** for `main`: require a pull request, require the `CI` check (the
   aggregate job), and block force pushes and deletion. A tag ruleset that limits creating `v*`
   tags to maintainers keeps releases with them.
