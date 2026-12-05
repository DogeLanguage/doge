## What and why

<!-- What this changes and the problem it solves. Link the issue: "Closes #123". -->

## Definition of done

- [ ] `scripts/verify.sh` passes (fmt, clippy, guards, dup, doc, test, optimized, fuzz, deps, release, msrv, vscode).
- [ ] Tests cover the change: unit tests next to the code, and an `examples/*.doge` with its `.out`
      for anything a Doge program can observe.
- [ ] Language surface touched? `docs/` updated in this change (SYNTAX, GRAMMAR, STDLIB, CLI,
      ERRORS, PACKAGING as relevant) and the writing-doge skill refreshed.
- [ ] New error messages follow `docs/ERRORS.md`: meme headline, precise detail, concrete fix hint.
- [ ] User-visible change? A line under `## [Unreleased]` in `CHANGELOG.md`, with **Breaking:** and
      the migration when it breaks programs.
- [ ] Crate or folder added or removed? The maintaining-agents skill was run.
