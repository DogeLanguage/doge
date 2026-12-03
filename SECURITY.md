# Security policy

## Supported versions

Doge is before 1.0. Security fixes land on `main` and ship in the next release; only the latest
release gets them. Upgrade with `cargo install --locked dogelang` or a binary from the
[releases page](https://github.com/DogeLanguage/doge/releases).

| Version | Supported |
| --- | --- |
| Latest release | Yes |
| Anything older | No |

## Reporting a vulnerability

Report it privately through
[GitHub's private vulnerability reporting](https://github.com/DogeLanguage/doge/security/advisories/new).
Please do not open a public issue, pull request, or discussion for it.

Include the doge version (`cargo install --list` shows it for a crates.io install, the archive
name for a downloaded binary), your OS and CPU, the smallest `.doge` program or input that shows
the problem, and what you expected instead. Once a fix is released, the advisory is published
with credit to you unless you ask otherwise.

## What counts as a security bug

Doge runs programs you choose to run, with your permissions: a script that deletes files or
opens sockets because it was written to is working as intended. A security bug is a way for
**input** (data a program reads, a file or HTTP response it parses, or source `doge` compiles) to
break the guarantees Doge makes:

- a panic, abort, crash, hang, or unbounded memory growth in `doge` or a program it built, caused
  by input, where Doge promises a catchable error (`docs/ERRORS.md`);
- `howl` accepting a TLS certificate it should reject, or sending data in the clear over `https`;
- `crypto` producing predictable tokens, a wrong digest or HMAC, or a comparison that leaks
  timing;
- `doge` running code, writing files, or fetching dependencies that the program and its
  `doge.toml` did not ask for, including through the build cache;
- a vulnerable dependency that a Doge program or the `doge` binary actually reaches.

Ordinary bugs, wrong results that input cannot steer, and crashes that need a modified `doge`
belong in a normal [issue](https://github.com/DogeLanguage/doge/issues/new/choose).
