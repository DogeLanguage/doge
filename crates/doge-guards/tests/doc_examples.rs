//! Every ```doge block in the docs, the README, and the skills parses and checks
//! with the real compiler front end, so a documented example can never drift
//! from the language and is a whole script a reader can paste and run: it ends with
//! its closing top-level `wow`.
//! A block fenced ```doge fragment is intentionally partial (a lone
//! statement, a module import, an error on purpose) and must fail to check: a
//! fragment that checks clean drops the marker. The guard itself runs nothing.

use doge_guards::contract::fail_unless;
use doge_guards::repo::{doc_files, read_rel};

const FENCE: &str = "```";
const LANGUAGE: &str = "doge";
const FRAGMENT: &str = "fragment";
/// Each compile-diagnostic entry's example fails on purpose and is left out here:
/// the compiler's own index test checks it raises exactly that entry's code, and
/// `doge explain` prints the entries verbatim, so their fences stay plain.
const ERROR_INDEX: &str = "crates/doge-compiler/ERROR_INDEX.md";
const CODE_ENTRY_HEADING: &str = "### E";

struct Block {
    rel: String,
    /// The line of the opening fence, so a diagnostic's block line maps back to the doc.
    fence: u32,
    fragment: bool,
    source: String,
}

impl Block {
    fn at(&self) -> String {
        format!("{}:{}", self.rel, self.fence)
    }
}

fn blocks(rel: &str, text: &str) -> Vec<Block> {
    let mut found = Vec::new();
    let mut open: Option<(Block, usize)> = None;
    let mut in_code_entry = false;
    for (number, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        if let Some((mut block, block_indent)) = open.take() {
            if trimmed.starts_with(FENCE) {
                if !in_code_entry {
                    found.push(block);
                }
            } else {
                block
                    .source
                    .push_str(line.get(block_indent..).unwrap_or(trimmed));
                block.source.push('\n');
                open = Some((block, block_indent));
            }
            continue;
        }
        if trimmed.starts_with('#') {
            in_code_entry = rel == ERROR_INDEX && trimmed.starts_with(CODE_ENTRY_HEADING);
        }
        let Some(info) = trimmed.strip_prefix(FENCE) else {
            continue;
        };
        let mut words = info.split([' ', ',']).filter(|word| !word.is_empty());
        if words.next() != Some(LANGUAGE) {
            continue;
        }
        let fragment = words.any(|word| word == FRAGMENT);
        let block = Block {
            rel: rel.to_string(),
            fence: number as u32 + 1,
            fragment,
            source: String::new(),
        };
        open = Some((block, indent));
    }
    found
}

/// The errors `source` fails with, located in the doc, or `None` when it checks
/// (warnings do not fail an example).
fn diagnose(block: &Block, source: &str) -> Option<String> {
    let located = |diags: doge_compiler::Diagnostics| {
        let mut diags = diags.into_vec();
        diags.retain(|diag| diag.severity() == doge_compiler::Severity::Error);
        for diag in &mut diags {
            let data = &mut **diag;
            let labels = data.labels.iter_mut().map(|label| &mut label.span);
            for span in std::iter::once(&mut data.span).chain(labels) {
                span.line += block.fence;
                span.end_line += block.fence;
            }
        }
        (!diags.is_empty()).then(|| doge_compiler::Diagnostics::from(diags).render())
    };
    let script = match doge_compiler::parse(&block.rel, source) {
        Ok(script) => script,
        Err(diags) => return located(diags),
    };
    let program = match doge_compiler::single_file_program(&block.rel, source, script) {
        Ok(program) => program,
        Err(diags) => return located(diags),
    };
    located(doge_compiler::check_program(&program))
}

fn check(block: &Block) -> Option<String> {
    diagnose(block, &block.source)
}

#[test]
fn doc_examples_parse_and_check() {
    let mut problems = Vec::new();
    let mut seen = 0;
    for rel in doc_files().expect("list the docs") {
        let text = read_rel(&rel).unwrap_or_else(|err| panic!("read {rel}: {err}"));
        for block in blocks(&rel, &text) {
            seen += 1;
            match (check(&block), block.fragment) {
                (None, false) | (Some(_), true) => {}
                (Some(diagnostic), false) => problems.push(format!(
                    "{} does not check:\n{}",
                    block.at(),
                    diagnostic.trim_end().replace('\n', "\n      ")
                )),
                (None, true) => problems.push(format!(
                    "{} is marked `{FRAGMENT}` but checks clean: fence it as plain ```{LANGUAGE}",
                    block.at()
                )),
            }
        }
    }
    assert!(seen > 0, "no ```{LANGUAGE} blocks found in the docs");
    fail_unless(
        problems,
        &format!(
            "Fix the example so it parses and checks as a whole script ending in `wow`, or, \
             when it is partial on purpose, fence it ```{LANGUAGE} {FRAGMENT} \
             (crates/doge-guards/AGENTS.md)."
        ),
    );
}

#[test]
fn blocks_are_found_with_their_markers() {
    let text = "intro\n```doge\nbark 1\nwow\n```\n  ```doge fragment\n  bark x\n  wow\n  ```\n```doge\nbark 2\n```\n```sh\nls\n```\n";
    let found = blocks("t.md", text);
    assert_eq!(found.len(), 3);
    assert_eq!(
        (found[0].at(), found[0].fragment, found[0].source.as_str()),
        ("t.md:2".to_string(), false, "bark 1\nwow\n")
    );
    assert_eq!(
        (found[1].at(), found[1].fragment, found[1].source.as_str()),
        ("t.md:6".to_string(), true, "bark x\nwow\n")
    );
    assert_eq!(check(&found[0]), None);
    let missing = check(&found[1]).expect("x is undeclared");
    assert!(missing.contains("t.md:7"), "{missing}");
    let unclosed = check(&found[2]).expect("a script ends with wow");
    assert!(unclosed.contains("E0202"), "{unclosed}");
}

#[test]
fn error_index_code_entries_are_left_to_the_compiler() {
    let text = "### E0101: x\n```doge\nbark 1 @ 2\n```\n### TypeError\n```doge\nbark 1\n```\n";
    let found = blocks(ERROR_INDEX, text);
    assert_eq!(found.len(), 1);
    assert_eq!(
        (found[0].at(), found[0].source.as_str()),
        (format!("{ERROR_INDEX}:6"), "bark 1\n")
    );
    assert_eq!(blocks("t.md", text).len(), 2);
}
