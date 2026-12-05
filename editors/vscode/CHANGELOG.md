# Changelog

All notable changes to the Doge extension for VS Code are recorded here. The format follows
[Keep a Changelog 1.1](https://keepachangelog.com/en/1.1.0/). The language server itself ships
with `doge`; its changes are in the [Doge changelog](https://github.com/DogeLanguage/doge/blob/main/CHANGELOG.md).

## [Unreleased]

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

## [0.3.0]

### Added

- Diagnostics and completion from `doge lsp`, the Doge language server.
- Rainbow syntax highlighting for doge-speak groups, and the Doge file icon.
