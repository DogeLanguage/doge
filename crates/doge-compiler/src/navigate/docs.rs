//! The documentation of each builtin, stdlib module, and stdlib member, as
//! docs/STDLIB.md writes it. `stdlib_docs.tsv` is generated from that file by the
//! `stdlib_hover_docs` guard (`DOGE_BLESS=1` regenerates it), so the two never
//! drift: STDLIB.md stays the one place this text is written.

const STDLIB_DOCS: &str = include_str!("stdlib_docs.tsv");

/// One entry: what a call returns (a module's: its one-line title) and what it
/// means, both Markdown.
pub(super) struct Doc {
    pub(super) returns: &'static str,
    pub(super) meaning: &'static str,
}

/// What an entry documents; the key is `name` for a builtin or module and
/// `module.member` for a member.
#[derive(Clone, Copy)]
pub(super) enum DocKind {
    Builtin,
    Module,
    Member,
}

impl DocKind {
    fn tag(self) -> &'static str {
        match self {
            DocKind::Builtin => "builtin",
            DocKind::Module => "module",
            DocKind::Member => "member",
        }
    }
}

pub(super) fn doc(kind: DocKind, key: &str) -> Option<Doc> {
    STDLIB_DOCS.lines().find_map(|line| {
        let mut fields = line.split('\t');
        let (tag, name, returns, meaning) = (
            fields.next()?,
            fields.next()?,
            fields.next()?,
            fields.next()?,
        );
        (tag == kind.tag() && name == key).then_some(Doc { returns, meaning })
    })
}
