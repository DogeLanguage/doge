# Doge Packaging & Distribution

How Doge programs and their dependencies are packaged, shared, and installed. The
command surface is in [CLI.md](CLI.md); the import semantics are in
[SYNTAX.md](SYNTAX.md) §9.

## Installing the compiler

`doge bark` and `doge build` compile scripts through `rustc`/`cargo`, so they need a
[Rust](https://rustup.rs) toolchain, Rust 1.86 or newer. `doge repl`, `doge test`,
`doge check`, `doge fmt`, and `doge lsp` run without one.

### Prebuilt binaries

Every [release](https://github.com/DogeLanguage/doge/releases) attaches one archive per
platform, named `doge-vX.Y.Z-<target>`:

| Platform | Target |
| --- | --- |
| Linux x86_64, any distribution (static) | `x86_64-unknown-linux-musl` (`.tar.gz`) |
| Linux x86_64, glibc 2.35 or newer | `x86_64-unknown-linux-gnu` (`.tar.gz`) |
| Linux aarch64, any distribution (static) | `aarch64-unknown-linux-musl` (`.tar.gz`) |
| macOS, Apple silicon | `aarch64-apple-darwin` (`.tar.gz`) |
| macOS, Intel | `x86_64-apple-darwin` (`.tar.gz`) |
| Windows x86_64 | `x86_64-pc-windows-msvc` (`.zip`) |

Each archive holds one folder with the `doge` binary (`doge.exe` on Windows), `LICENSE`, and
`THIRD-PARTY-LICENSES`; put the binary on your `PATH`. The Windows binary carries its own C
runtime, so it needs no Visual C++ Redistributable. The macOS binaries are not notarized: a
browser marks a download as quarantined and Gatekeeper refuses to start it, so clear the mark
once with `xattr -d com.apple.quarantine doge` (a download with `curl` or `cargo binstall` is
not marked).
[`cargo binstall dogelang`](https://github.com/cargo-bins/cargo-binstall) downloads and
installs the right one; on Linux it always takes the static musl build, which runs whatever
the glibc version. The release also attaches the VS Code extension,
`doge-vscode-X.Y.Z.vsix` (install it with `code --install-extension`; its version is the doge
version), covered by the same `SHA256SUMS` and build attestations as the archives. Its bundled
npm packages' licenses ship inside it, in `THIRD-PARTY-LICENSES`.

### Verifying a download

The release also carries `SHA256SUMS`, and every archive has a GitHub build provenance
attestation that proves it was built by this repository's release workflow from the tagged
commit:

```sh
sha256sum --check --ignore-missing SHA256SUMS   # macOS: shasum -a 256 --check --ignore-missing SHA256SUMS
gh attestation verify doge-vX.Y.Z-<target>.tar.gz --repo DogeLanguage/doge
```

Each binary also embeds the exact list of crates it was built from, so
[`cargo audit bin`](https://crates.io/crates/cargo-audit) can check an installed `doge`
against the RustSec advisory database.

### From crates.io

```sh
cargo install --locked dogelang
```

`--locked` builds with the dependency versions the release was tested with. An installed
`doge` builds scripts on its own: the generated crate depends on the matching published
`doge-runtime` version, so no source checkout is required.

`cargo install` builds with Cargo's default release profile, so its `doge` has integer overflow
checks off; the prebuilt binaries keep them on as a second line of defence. A Doge program
behaves the same under both: the runtime and the interpreter compute every value with checked
arithmetic, and CI runs the engine suites against a build made exactly like `cargo install`'s.

### What a binary contains

The `doge` binary contains Doge's own code (Apache-2.0, `LICENSE`), the Rust standard library
(MIT or Apache-2.0), and the crates listed in `THIRD-PARTY-LICENSES`, each under its own
license (MIT, Apache-2.0, ISC, BSD-3-Clause, Unicode-3.0, CDLA-Permissive-2.0). Passing the
binary on means passing those two files on with it.

A program `doge build` makes contains the Doge runtime (`doge-runtime`, Apache-2.0), its
dependencies, and the Rust standard library. Its notices are the ones in the
`THIRD-PARTY-LICENSES` of the same doge release, which covers the runtime's dependencies too;
ship that file and `LICENSE` with a binary you give to others.

It also contains the source lines its error reports show, without their comments, under each
file's path inside its project (a dependency's under `<name>-<version>/`; a script outside any
project under the path it was given). No directory of the machine that built it is embedded:
the build remaps the cargo home, the Rust toolchain, the doge cache, and the runtime source to
`/cargo`, `/rust`, `/doge-cache`, and `/doge-runtime`.

## Projects and the manifest

A **project** is a directory with a `doge.toml` manifest at its root. Everything a
project needs (its name, entry point, and dependencies) is declared there, and
the project root it sits in is the anchor imports resolve against.

```toml
[package]
name = "my_app"        # required; also the default `doge build` binary name
version = "0.1.0"       # optional SemVer 2.0.0, defaults to "0.0.0"
entry = "main.doge"     # optional, defaults to "main.doge"; relative to the root
doge = ">=0.4"          # optional: the doge versions this project builds with

[dependencies]
greet = { path = "lib/greet" }                                # a local package
cool  = { git = "https://github.com/u/cool", tag = "v1.0.0" } # a git package
```

Scaffold a fresh project with `doge new <name>`: it writes a `doge.toml`, a
runnable `main.doge` with a sample module and its test, a `README.md`, and a
`.gitignore`, and starts a git repository. `doge init` turns an existing directory
into a project the same way, keeping the files already there ([CLI.md](CLI.md#projects-and-dependencies)).

`doge bark`, `doge build`, and `doge check` run without a script path inside a
project: they use `[package].entry`. Passing a path works too. Projects are opt-in:
a bare script with no `doge.toml` anywhere above it has no dependencies, so its
imports resolve to stdlib modules and local files.

The manifest format is a small, strict subset of TOML: `[package]` and
`[dependencies]` tables, `key = "string"` pairs, and inline-table dependency values.
Anything outside that subset is a doge-flavored error naming the line, and so is a
repeated section or key. The `name` follows the `doge new` rule (a letter, then
letters, digits, `-`, `_`), so `doge build` never writes outside the current
directory. The `entry` is a relative path inside the project (no `..`, not absolute, `/`
between directories), so a package never builds a file outside its own directory; a
missing entry is reported at its `entry` line. `doge` is a Cargo-style requirement (`0.4` means `^0.4`; also `>=0.4, <0.6`,
`~0.4.1`, `=0.4.2`, `0.*`); a doge outside it stops with `very doge. much old.` (or
`much new.`) before building.

## Dependencies

A dependency is **itself a project**: a directory with its own `doge.toml`. The
key in `[dependencies]` is the local **alias**, a Doge identifier that is not a standard
library module's name (that module would win): `so <alias>` imports that package's
entry module, exactly like a local module (member access, first-class functions,
constants, and classes all work the same; see [SYNTAX.md](SYNTAX.md) §9). A
dependency may declare its own dependencies; the whole graph is resolved
transitively, and each package sees only the dependencies it declares.

Two sources are supported (there is no central registry):

- **Path**: `{ path = "lib/greet" }` resolves relative to the declaring package's
  root. Best for packages in the same repository or a local checkout.
- **Git**: `{ git = "<url>", tag = "v1.0.0" }` clones a repository. Pin the
  revision with exactly one of `rev` (a commit sha), `tag`, or `branch`; with none,
  the repository's default branch is used.

Warnings in a git package's files (and in the path dependencies it declares) are not
shown, and `doge check --deny-warnings` ignores them: they are its author's to fix,
as cargo caps the lints of a dependency that is not local. Its errors still show.
A path dependency is your own code, so its warnings show like the project's.

### Import resolution order

A bare `so <name>` resolves in this order:

1. a built-in stdlib module ([STDLIB.md](STDLIB.md#modules));
2. a **declared dependency** of the package that owns the importing file;
3. a sibling `<name>.doge` next to the importing file.

If a name is *both* a declared dependency and an on-disk sibling, the import is
ambiguous and doge asks you to rename one; it never guesses. A string-path import
`so "rel/path.doge"` always names a local file and is unaffected.

### The lockfile

`doge.lock` at the project root pins each git dependency's `(url, revision)` to a
commit; commit it so collaborators and CI build the same code. A pinned commit is
always the one checked out, fetched again if the cache lacks it; a revision is
resolved only when it has no pin, or by `doge update` (all git dependencies, or
`doge update <alias>`). Pins the manifest does not reach are dropped. With
`--locked`, a missing or unused pin is an error and the lock is never written. Each
repository is mirrored once into `<cache>/deps/git/<url-hash>/`, and each commit
checked out beside it; a cached commit builds offline.

## Sharing a program

- **Source**: share the project directory (`doge.toml` + `.doge` files, plus
  `doge.lock`). A recipient with `doge` and a Rust toolchain runs it with
  `doge bark`.
- **Binary**: `doge build` compiles the project to one self-contained native
  executable (`./<name>`, or `-o <path>`) that needs no doge or Rust to run.
  `--target <triple>` builds for another platform whose Rust target is installed;
  linking may also need that platform's linker.

## Editor support

The language server ([CLI.md](CLI.md)) resolves **path** dependencies from disk, so
a project's cross-package imports get full diagnostics and completion in the editor.
A git dependency that has not been fetched yet surfaces one honest diagnostic
pointing you at `doge bark` (which fetches it) rather than a false "unknown module".
