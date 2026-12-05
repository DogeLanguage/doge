# Changelog

All notable changes to the Doge extension for VS Code are recorded here. The format follows
[Keep a Changelog 1.1](https://keepachangelog.com/en/1.1.0/). The language server itself ships
with `doge`; its changes are in the [Doge changelog](https://github.com/DogeLanguage/doge/blob/main/CHANGELOG.md).

## [Unreleased]

## [0.4.0] - 2026-12-05

### Added

- Highlighting for raw strings `r"…"`, multiline strings `"""…"""`, and format specs in
  interpolation holes (`"{price:,.2f}"`); the rainbow colouring skips their text.
- Hover, go to definition, find references, rename, the outline, formatting, and quick fixes,
  served by `doge lsp`.
- A "Restart Doge language server" command, and the `doge.trace.server` setting to log the
  protocol traffic.
- A clear message with install instructions when the `doge` binary is not found.
- Workspace Trust: highlighting works everywhere, and the language server starts once the
  workspace is trusted (`doge.serverPath` comes only from your user settings until then).
- `{` `}` bracket pairs, indentation after a line ending in `:` (and after `pls` and
  `oh no err!`), outdenting `wow`, `else:`, `elif …:`, and `oh no err!`, and folding by indentation.
- A Marketplace icon, this changelog, and the license; the extension is bundled into one file.
- `THIRD-PARTY-LICENSES`, the licenses of the npm packages bundled into the extension.

### Changed

- The extension version is the doge version it ships with: it jumps from 0.3.0 to the next doge
  release and moves with doge from then on.

### Fixed

- Highlighting no longer ends a string early when an interpolation hole holds a string or braces
  (`"{d["such"]} {"wow".upper()} {len({1, 2})}"`).
- The language server checks only files on disk and unsaved buffers, not old revisions shown in
  a git diff.

## [0.3.0] - 2026-07-14

### Added

- Diagnostics and completion from `doge lsp`, the Doge language server.
- Rainbow syntax highlighting for doge-speak groups, and the Doge file icon.
