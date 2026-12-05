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
  (`cargo install --locked cargo-deny@0.22.2`), Docker or Podman (actionlint and zizmor on the
  workflows), and for the fuzz stage the nightly in `fuzz/rust-toolchain.toml` plus
  [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) (`scripts/fuzz.sh --help` has both commands).
- Longer runs CI does nightly when main changed: `scripts/fuzz.sh` (default 60 s per target),
  `scripts/differential.sh` (thousands of generated programs on both engines), and
  `scripts/coverage.sh`.

## Making a change

1. Branch from `main`; `main` only takes merges through pull requests.
2. Make the change, with tests: unit tests next to the code, an `examples/*.doge` program with its
   `.out` that shows a reader the feature, and for a bug fix or an error path a case in
   `crates/dogelang/tests/parity/cases` (its `.stdout` and `.stderr` pin the output on both
   engines).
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
   in `Cargo.toml`, and the VS Code extension's version with
   `npm version X.Y.Z --no-git-tag-version` in `editors/vscode` (a guard keeps the two equal).
   In both `CHANGELOG.md` and `editors/vscode/CHANGELOG.md`, rename `## [Unreleased]` to
   `## [X.Y.Z] - YYYY-MM-DD` above a fresh empty `## [Unreleased]` (when the extension has no
   changes, its section says so in one line), and update the compare links at the bottom of
   `CHANGELOG.md`. Merge it.
2. Tag the merge commit on `main` and push the tag:
   `git tag -a vX.Y.Z -m vX.Y.Z && git push origin vX.Y.Z`.
3. The workflow checks the tag against both versions and both changelogs, runs CI (skipped when a
   green CI run already tested the same files, such as the merged pull request), drafts the
   GitHub release, builds, smoke-tests, and attests every target and the extension, publishes
   the crates to crates.io (skipping any already there), uploads the archives and `SHA256SUMS`,
   and publishes the release. The `publish to crates.io` job waits for approval in the
   `release` environment.
4. Fill in [.github/release-notes-template.md](.github/release-notes-template.md) from both
   changelog sections and paste it into the release.

The same workflow rehearses a release without a tag: on a pull request that touches what it
builds, weekly when main changed that week, and from the Actions tab (Run workflow). A rehearsal
builds and smoke-tests every archive and the extension and skips creating, attesting, and publishing.

If a run fails, see the recovery rules in [AGENTS.md](AGENTS.md#releases): rerun failed jobs for
a transient failure; re-tag the same version only while none of its crates is on crates.io,
otherwise release the next patch version.

### One-time setup

Repository settings the workflows rely on but cannot set themselves. The release workflow
publishes with crates.io [trusted publishing](https://crates.io/docs/trusted-publishing), so no
long-lived token is stored.

1. **Release environment:** Settings, Environments, New environment `release`. Under Deployment
   protection rules, tick Required reviewers and add yourself; under Deployment branches and
   tags, choose Selected branches and tags and add the tag rule `v*`.
2. **crates.io trusted publishing:** for each of `doge-runtime`, `doge-compiler`, `doge-interp`,
   `doge-lsp`, and `dogelang`, open the crate on crates.io, Settings, Trusted Publishing, Add,
   GitHub, with owner `DogeLanguage`, repository `doge`, workflow filename `release.yml`, and
   environment `release`. Fill in the environment, never leave it blank: the `build` and
   `vscode` jobs also hold `id-token: write` (for attestations) while running third-party build
   scripts, and a publisher without an environment would accept their tokens too. A new crate
   must be published once by hand with a token before this is possible.
3. **Old token:** after the first release through trusted publishing, delete the
   `CARGO_REGISTRY_TOKEN` secret (Settings, Secrets and variables, Actions) and revoke the token
   on crates.io (Account Settings, API Tokens).
4. **Security:** Settings, Advanced Security (Code security): enable Private vulnerability
   reporting (SECURITY.md relies on it), Dependabot alerts, and Dependabot security updates.
   The alerts are the only advisory watch between pull requests, since `cargo deny` runs on
   pull requests and pushes only.
5. **Rulesets:** Settings, Rules, Rulesets. A branch ruleset on the default branch: Require a
   pull request before merging, Require status checks to pass with the `CI` check (the
   aggregate job), Block force pushes, and Restrict deletions. A tag ruleset on `v*`: Restrict
   creations, Restrict updates, and Restrict deletions, with only maintainers (the Repository
   admin role) in the bypass list.
6. **Actions:** Settings, Actions, General. Workflow permissions: Read repository contents and
   packages permissions, and untick Allow GitHub Actions to create and approve pull requests.
   Fork pull request workflows from outside collaborators: Require approval for all external
   contributors. Optionally tick Require actions to be pinned to a full-length commit SHA and
   allow only `actions/*`, `github/codeql-action`, `dtolnay/rust-toolchain`,
   `Swatinem/rust-cache`, `taiki-e/install-action`, `rust-lang/crates-io-auth-action`, and
   `ossf/scorecard-action`.
7. **Code scanning:** keep CodeQL default setup off (Settings, Advanced Security, CodeQL
   analysis): with it on, GitHub rejects the upload of the advanced `codeql.yml` workflow.
8. **Releases:** Settings, General, Releases: enable Immutable releases. It fits the draft,
   upload, then publish flow and freezes a release's assets and tag once it is published.
9. **Visibility:** keep the repository public. Build attestations on the free plan, the
   `ubuntu-24.04-arm` runner, and Scorecard's published results depend on it.
10. **Optional, macOS notarization:** with an Apple Developer ID Application certificate and a
    notarization app-specific password, the macOS binaries can be signed and notarized so
    Gatekeeper accepts a browser download; store the certificate and credentials as `release`
    environment secrets and add the signing steps to the `build` job. Until then
    `docs/PACKAGING.md` documents clearing the quarantine mark.
