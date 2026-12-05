<p align="center">
  <img src="https://raw.githubusercontent.com/DogeLanguage/doge/main/brand/assets/doge-banner.png" alt="doge, such language, much wow" width="720">
</p>

<p align="center">
  <a href="https://github.com/DogeLanguage/doge/stargazers"><img src="https://img.shields.io/github/stars/DogeLanguage/doge?style=flat&label=shibes%20wowed&color=f4b400" alt="Stars"></a>
  <a href="https://github.com/DogeLanguage/doge/commits/main"><img src="https://img.shields.io/github/last-commit/DogeLanguage/doge/main?label=last%20bark" alt="Last commit"></a>
  <a href="https://github.com/DogeLanguage/doge/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/DogeLanguage/doge/ci.yml?branch=main&label=very%20build" alt="CI"></a>
  <a href="https://github.com/DogeLanguage/doge/issues"><img src="https://img.shields.io/github/issues/DogeLanguage/doge?label=much%20borks" alt="Open issues"></a>
  <a href="https://github.com/DogeLanguage/doge/blob/main/LICENSE"><img src="https://img.shields.io/github/license/DogeLanguage/doge?label=such%20license" alt="License"></a>
  <a href="https://www.bestpractices.dev/projects/17515"><img src="https://img.shields.io/cii/level/17515?label=so%20secure" alt="OpenSSF Best Practices"></a>
  <img src="https://img.shields.io/badge/wow-555" alt="wow">
</p>

Doge is a dynamically typed scripting language that feels like a high-level scripting language and runs like a compiled one.
Your script is translated to Rust and built ahead of time, so you write short, readable code and ship a fast native binary.

- **Native, cached builds.** A `.doge` script becomes Rust source and then a native executable. Builds are cached by content, so running an unchanged script again starts instantly.
- **No sharp edges.** There is one string type, indexed by character. Integers grow instead of wrapping, up to
  32 MiB per number, and compare exactly with floats. Values are reference counted, so there is no garbage collector, no `unsafe`, and no ownership rules to learn.
- **Robust by default.** Every runtime error can be caught with `pls`/`oh no`, so one bad value doesn't take the whole program down. Static checks catch mistakes before a build even starts.
- **Helpful errors.** Errors point at the exact line and column with a caret, name the error, and suggest a concrete fix when there is one. You debug Doge, not Rust.

## Example

```doge
so nerd

such greet much name:
    bark "much hello " + name
wow

for shibe in ["kabosu", "cheems", "walter"]:
    pls
        greet(shibe)
    oh no err!
        bark "very error: " + err

bark "sqrt of 16 is " + str(nerd.sqrt(16))
wow
```

## Installation
> [!NOTE]
> Doge compiles scripts with a [Rust](https://rustup.rs) toolchain.

You can download prebuilt `doge` for Linux, macOS, or Windows from the [releases page](https://github.com/DogeLanguage/doge/releases) or build it from source using:

```sh
cargo install dogelang
```

## Usage

| Command | Effect |
|---|---|
| `doge new <name>` | create a project (`doge.toml`, `main.doge`, a sample module and test, `README.md`, `.gitignore`) |
| `doge init` | make the current directory a project, keeping its files |
| `doge bark script.doge` | compile (cached) and run; `doge < script.doge` runs stdin |
| `doge build script.doge` | compile the binary to `./<name>` (or `-o <path>`) |
| `doge check [paths]` | parse and check scripts and directories only, no build |
| `doge fmt [paths]` | format files and directories in place; `--check` and `--diff` only report |
| `doge test [paths]` | run the `test`-prefixed functions (`--filter`, `--junit`) and report pass/fail |
| `doge update [dependency]` | re-resolve git dependencies into `doge.lock` |
| `doge cache clean` | empty the build cache (`doge cache dir` shows where it is) |
| `doge explain <code>` | explain an error code such as `E0301` |
| `doge lsp` | start the language server for editors |
| `doge repl` (or bare `doge`) | interactive interpreter, evaluate Doge with no build |
| `doge help [command]` | help for `doge` or a command (also `--help`) |

To learn about the language, follow the [tutorial](https://github.com/DogeLanguage/doge/blob/main/docs/TUTORIAL.md) or look at our example [`tour.doge`](https://github.com/DogeLanguage/doge/blob/main/examples/tour.doge).

## Documentation

Tutorials and reference documents can be found [here](https://github.com/DogeLanguage/doge/blob/main/docs/README.md).

## Contributing

See [CONTRIBUTING.md](https://github.com/DogeLanguage/doge/blob/main/CONTRIBUTING.md) and the [changelog](https://github.com/DogeLanguage/doge/blob/main/CHANGELOG.md) for what changed in each
release.

Report security problems privately as [SECURITY.md](https://github.com/DogeLanguage/doge/blob/main/SECURITY.md) describes.

## License

[Apache 2.0](https://github.com/DogeLanguage/doge/blob/main/LICENSE).
