//! `docs/GRAMMAR.md` is a complete ISO EBNF grammar: every name a rule uses is defined once,
//! every rule is reachable from `script`, and the compiler's keywords are its terminals.

use std::collections::{BTreeMap, BTreeSet};

use doge_guards::contract::{fail_unless, names, set_diff};

use super::{keyword_set, read, FUSED_KEYWORD};

const GRAMMAR: &str = "docs/GRAMMAR.md";
const EBNF_FENCE: &str = "```ebnf";
const START: &str = "script";
const KEYWORD_RULE: &str = "keyword";

#[derive(Debug, PartialEq)]
enum Piece {
    Name(String),
    Terminal(String),
    Define,
    End,
}

/// The text of every ```ebnf block, one after another.
fn ebnf_text(doc: &str) -> String {
    let mut text = String::new();
    let mut inside = false;
    for line in doc.lines() {
        let fence = line.trim_start();
        if inside && fence.starts_with("```") {
            inside = false;
        } else if inside {
            text.push_str(line);
            text.push('\n');
        } else if fence == EBNF_FENCE {
            inside = true;
        }
    }
    text
}

/// Names, quoted terminals, `=` and `;`; comments `(* *)`, special sequences `? ?`, and the
/// other operators are dropped.
fn pieces(text: &str) -> Vec<Piece> {
    let chars: Vec<char> = text.chars().collect();
    let mut found = Vec::new();
    let mut at = 0;
    let skip_to = |from: usize, close: &[char]| {
        (from..chars.len())
            .find(|&i| chars[i..].starts_with(close))
            .map_or(chars.len(), |i| i + close.len())
    };
    while at < chars.len() {
        let c = chars[at];
        if chars[at..].starts_with(&['(', '*']) {
            at = skip_to(at + 2, &['*', ')']);
        } else if c == '?' {
            at = skip_to(at + 1, &['?']);
        } else if c == '"' || c == '\'' {
            let end = skip_to(at + 1, &[c]);
            found.push(Piece::Terminal(
                chars[at + 1..end.saturating_sub(1)].iter().collect(),
            ));
            at = end;
        } else if c.is_ascii_alphabetic() || c == '_' {
            let end = (at..chars.len())
                .find(|&i| !(chars[i].is_ascii_alphanumeric() || chars[i] == '_'))
                .unwrap_or(chars.len());
            found.push(Piece::Name(chars[at..end].iter().collect()));
            at = end;
        } else {
            match c {
                '=' => found.push(Piece::Define),
                ';' => found.push(Piece::End),
                _ => {}
            }
            at += 1;
        }
    }
    found
}

#[derive(Default)]
struct Rule {
    names: BTreeSet<String>,
    terminals: BTreeSet<String>,
}

/// Each rule by name, plus every name defined more than once.
fn rules(pieces: &[Piece]) -> (BTreeMap<String, Rule>, Vec<String>) {
    let mut rules: BTreeMap<String, Rule> = BTreeMap::new();
    let mut twice = Vec::new();
    let mut current: Option<String> = None;
    for (index, piece) in pieces.iter().enumerate() {
        match (piece, &current) {
            (Piece::Name(name), None) if pieces.get(index + 1) == Some(&Piece::Define) => {
                if rules.insert(name.clone(), Rule::default()).is_some() {
                    twice.push(name.clone());
                }
                current = Some(name.clone());
            }
            (Piece::End, _) => current = None,
            (Piece::Name(used), Some(rule)) => {
                rules
                    .entry(rule.clone())
                    .or_default()
                    .names
                    .insert(used.clone());
            }
            (Piece::Terminal(text), Some(rule)) => {
                rules
                    .entry(rule.clone())
                    .or_default()
                    .terminals
                    .insert(text.clone());
            }
            _ => {}
        }
    }
    (rules, twice)
}

fn reachable(rules: &BTreeMap<String, Rule>) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut todo = vec![START.to_string()];
    while let Some(name) = todo.pop() {
        if let Some(rule) = rules.get(&name).filter(|_| seen.insert(name.clone())) {
            todo.extend(rule.names.iter().cloned());
        }
    }
    seen
}

#[test]
fn grammar_is_complete() {
    let (rules, twice) = rules(&pieces(&ebnf_text(&read(GRAMMAR))));
    let defined: BTreeSet<String> = rules.keys().cloned().collect();
    let used: BTreeSet<String> = rules.values().flat_map(|r| r.names.clone()).collect();
    let terminals: BTreeSet<String> = rules.values().flat_map(|r| r.terminals.clone()).collect();
    let mut problems: Vec<String> = twice
        .iter()
        .map(|name| format!("`{name}` is defined more than once"))
        .collect();
    problems.extend(
        used.difference(&defined)
            .map(|name| format!("`{name}` is never defined")),
    );
    let live = reachable(&rules);
    problems.extend(
        defined
            .difference(&live)
            .map(|name| format!("`{name}` is not reachable from `{START}`")),
    );
    problems.extend(
        keyword_set()
            .difference(&terminals)
            .map(|word| format!("keyword `{word}` appears in no rule")),
    );
    let table = names(
        keyword_set()
            .into_iter()
            .filter(|word| word != FUSED_KEYWORD),
    );
    let listed = rules
        .get(KEYWORD_RULE)
        .map(|rule| rule.terminals.clone())
        .unwrap_or_default();
    problems.extend(set_diff(
        &format!("the `{KEYWORD_RULE}` rule"),
        &listed,
        &table,
    ));
    fail_unless(
        problems,
        &format!(
            "{GRAMMAR}'s ```ebnf blocks are the whole grammar: define every name a rule uses, \
             reach every rule from `{START}`, and list exactly crates/doge-compiler/src/keywords.rs \
             `KEYWORDS` in the `{KEYWORD_RULE}` rule."
        ),
    );
}

#[test]
fn pieces_skip_comments_and_special_sequences() {
    let text = "a = b , \"=\" | ? any ; text ? (* c = d ; *) ;\nb = 'x' ;";
    let (rules, twice) = rules(&pieces(text));
    assert!(twice.is_empty());
    assert_eq!(rules["a"].names, names(["b"]));
    assert_eq!(rules["a"].terminals, names(["="]));
    assert_eq!(rules["b"].terminals, names(["x"]));
    assert_eq!(reachable(&rules), BTreeSet::new());
}
