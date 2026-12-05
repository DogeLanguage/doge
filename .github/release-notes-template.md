# Doge release-notes template

Fill the `<...>` placeholders from the version's `CHANGELOG.md` section (and the extension's from
`editors/vscode/CHANGELOG.md`), drop unused sections,
and keep the fixed parts (the doge-speak tagline, the install and verify block, and the
`compare/vPREV...vX.Y.Z` link). The compare link only resolves once the `vX.Y.Z` tag is pushed.

```markdown
# What's New in vX.Y.Z

<doge-speak tagline, e.g. "Much X, very Y, wow.">

<one- or two-sentence summary of the release theme.>

## Breaking changes and migration

- **<What changed>** (#<issue>): <what a program that relied on the old behaviour sees now, and
  the exact change that makes it work again, with a before/after snippet when it helps.>

## <Section, e.g. Language & types>

- **<Feature name>** (#<issue>): <what it does, one to three sentences.>

## <Section, e.g. New stdlib modules>

- **`<module>`, <one-word purpose>** (#<issue>): <members and behaviour.>

## <Section, e.g. Improvements / Fixes>

- **<Change>** (#<issue>): <what changed.>

## VS Code extension

- <change from the version's section of editors/vscode/CHANGELOG.md.>

## Install

Download the archive for your platform below, or:

    cargo binstall dogelang        # prebuilt binary
    cargo install --locked dogelang
    code --install-extension doge-vscode-X.Y.Z.vsix   # the VS Code extension

Verify a download:

    sha256sum --check --ignore-missing SHA256SUMS
    gh attestation verify doge-vX.Y.Z-<target>.tar.gz --repo DogeLanguage/doge

**Full Changelog**: https://github.com/DogeLanguage/doge/compare/vPREV...vX.Y.Z
```
