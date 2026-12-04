# Doge for VS Code

Registers the `doge` language for `.doge` files, gives them the Doge mark as
their file icon, paints the source in **rainbow syntax highlighting** that
mirrors the doge meme, and runs the Doge language server (`doge lsp`) for:

- **Diagnostics**: exactly what `doge check` reports, on the file each problem is in.
- **Completion** of keywords, builtins, module members, and names in scope.
- **Hover**: function and object headers with the `#` comments above them, and
  the documentation of every builtin and stdlib member.
- **Go to definition**, **find references**, and **rename** (F2), across the files
  of your workspace, and **highlights** of every use of the name under the cursor.
- **Outline** (the symbols of a file) and **formatting** (`doge fmt`).
- **Quick fixes** (`Ctrl+.`): the one-edit fix of a misspelt name, another
  language's spelling, an unused variable or import, applied from the light bulb.

Editing follows Doge's indentation: Enter indents after a line ending in `:` (and
after `pls` and `oh no err!`), typing `wow`, `else:`, `elif …:`, or `oh no err!`
outdents, blocks fold by indentation, `#` toggles line comments, and `[]`, `()`,
and `{}` pair up.

## Requirements

The language features need the `doge` binary: install Doge as its
[README](https://github.com/DogeLanguage/doge#installation) describes. The
extension looks for `doge` on your `PATH`; if it is somewhere else, set
**`doge.serverPath`** to its full path. When it cannot find the binary, it says so
and offers the install instructions; highlighting works either way.

## Settings and commands

| Setting | Meaning |
| --- | --- |
| `doge.serverPath` | the `doge` executable (default: `doge` on `PATH`) |
| `doge.trace.server` | `off`, `messages`, or `verbose`: log the protocol traffic to the "Doge Language Server" output channel |

**Doge: Restart Doge language server** restarts the server, for example after
installing a new `doge`. Changing `doge.serverPath` restarts it too.

## Workspace Trust

In a workspace you have not trusted, the extension only highlights: the language
server runs the `doge` binary and fetches the project's git dependencies, so it
starts once you trust the workspace, and `doge.serverPath` is read from your user
settings only.

## Rainbow highlighting

Doge-speak reads like scattered meme text, so it's coloured like it too. Each
doge statement forms a *group* — a keyword plus the names it binds — and every
group takes the next colour of an 8-step rainbow as the file is read top to
bottom. Because the cycle advances per group, adjacent groups never share a
colour and a whole file looks like the doge meme rather than one flat colour per
keyword:

```doge
so nerd                     # so + nerd  → colour 1
such greet much name:       # such greet → colour 2, much name → colour 3
    bark "much hello"       # bark       → colour 4
wow                         # wow        → colour 5
```

Groups: `so <name>`, `such <name>`, `much <params>`, `many <name>`
(with `many <child> much <parent>` folding the parent class into the one group),
`very <name>`, `oh no <name>`, and the standalone keywords `bark`, `wow`, `pls`,
`bonk`, `bork`. Strings and comments are never recoloured, and universal
keywords (`if`, `for`, `return`, …), `super`, and literals (`true`/`false`/`none`)
keep your theme's colours — the rainbow is exclusively doge-speak groups.

A name carries its group's colour wherever it's used, not just where it's bound:
once `such age` (or `so nerd`, a `much` parameter, an `oh no` binding, …) fixes a
colour, every later reference to that name — `bark age`, a call `greet(...)`,
imported `nerd` — is painted the same colour instead of your theme default. Only
names bound by doge-speak are tracked; loop variables and undeclared identifiers
keep the theme colour.

The colours ship as defaults so the rainbow shows in **any** theme (dark or
light). To change them, override `editor.semanticTokenColorCustomizations` →
`rules` → `dogeRainbow1`…`dogeRainbow8` in your settings.

Implementation: a TextMate grammar (`syntaxes/doge.tmLanguage.json`) provides the
base scopes, and a semantic-token provider (`src/`) computes the per-group
rainbow. The keyword list in `src/tokenizer.js` mirrors
[`crates/doge-compiler/src/keywords.rs`](../../crates/doge-compiler/src/keywords.rs)
(`lookup`), and the grammar additionally mirrors the builtin names
([`builtins.rs`](../../crates/doge-compiler/src/builtins.rs)) and the stdlib module
names ([`stdlib.rs`](../../crates/doge-compiler/src/stdlib.rs)) — keep all three in
sync when a keyword, builtin, or module is added or removed
(`grammar.test.js` guards the grammar lists).

## Tests

```sh
cd editors/vscode
npm ci --ignore-scripts         # the pinned bundler, vsce, and test runner
node --test                     # unit tests: tokenizer, grammar, editing rules, packaging
npm run bundle                  # dist/extension.js
cargo build -p dogelang         # the server the smoke test runs
xvfb-run -a npm run smoke       # a pinned VS Code loads the extension (drop xvfb-run on a desktop)
```

## Install from source

```sh
cd editors/vscode
npm ci --ignore-scripts
npx vsce package --no-dependencies   # bundles, then writes doge-<version>.vsix
code --install-extension doge-*.vsix
```

Each Doge release also attaches the packaged `.vsix`. For quick local iteration,
run `npm run bundle`, then
`code --extensionDevelopmentPath=editors/vscode examples/tour.doge`.

The icon is [`brand/assets/doge-mark.svg`](../../brand/assets/doge-mark.svg) rendered on its
48 px grid and scaled 5× (`icons/doge.png`), and the file icon is
[`brand/assets/favicon.svg`](../../brand/assets/favicon.svg) (`icons/doge.svg`); keep both in
sync if the brand mark changes.
