use std::collections::BTreeSet;

use doge_guards::contract::fail_unless;
use doge_guards::md::{
    backticked, call_name, cells, is_table_row, lead, section_starting, sections,
};
use doge_guards::repo::{path, read_rel};

const STDLIB: &str = "docs/STDLIB.md";
const GENERATED: &str = "crates/doge-compiler/src/navigate/stdlib_docs.tsv";
const MEMBER_HEADER: [&str; 3] = ["Member", "Returns", "Meaning"];
const NOTICE: &str = "# Generated from docs/STDLIB.md by the doge-guards hover_docs test; \
                      edit STDLIB.md, then run DOGE_BLESS=1 cargo test -p doge-guards --test hover_docs";

/// A table cell or paragraph as one line of hover Markdown: links keep their text.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let Some((label, after)) = rest[open + 1..].split_once("](") else {
            break;
        };
        let Some(close) = after.find(')') else {
            break;
        };
        out.push_str(&rest[..open]);
        out.push_str(label);
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

struct Entry {
    kind: &'static str,
    key: String,
    returns: String,
    meaning: String,
}

fn builtin_entries(doc: &str) -> Vec<Entry> {
    let section = section_starting(doc, 2, "Builtins")
        .unwrap_or_else(|| panic!("{STDLIB} has no `## Builtins` section"));
    let mut seen = BTreeSet::new();
    let mut entries = Vec::new();
    for line in &section.body {
        let row = cells(line.text);
        if !is_table_row(line.text)
            || row.len() != 2
            || row[0] == "Builtin"
            || row[0].starts_with('-')
        {
            continue;
        }
        for token in backticked(&row[0]) {
            let name = call_name(token).to_string();
            if seen.insert(name.clone()) {
                entries.push(Entry {
                    kind: "builtin",
                    key: name,
                    returns: String::new(),
                    meaning: plain(&row[1]),
                });
            }
        }
    }
    entries
}

fn module_entries(doc: &str) -> Vec<Entry> {
    let modules: BTreeSet<&str> = doge_compiler::MODULES.iter().map(|m| m.name).collect();
    let mut entries = Vec::new();
    for section in sections(doc).iter().filter(|s| s.level == 3) {
        let Some(name) = backticked(section.title)
            .into_iter()
            .find(|token| modules.contains(token))
        else {
            continue;
        };
        let title = section.title.replacen(&format!("`{name}`"), "", 1);
        let paragraph: Vec<&str> = lead(section)
            .iter()
            .map(|line| line.text)
            .skip_while(|text| text.trim().is_empty())
            .take_while(|text| !text.trim().is_empty() && !is_table_row(text))
            .collect();
        entries.push(Entry {
            kind: "module",
            key: name.to_string(),
            returns: plain(title.trim_start_matches([':', ' ', '\u{2014}'])),
            meaning: plain(&paragraph.join(" ")),
        });
        let mut in_members = false;
        for line in &section.body {
            if !is_table_row(line.text) {
                in_members = false;
                continue;
            }
            let row = cells(line.text);
            if row == MEMBER_HEADER {
                in_members = true;
                continue;
            }
            if !in_members || row.len() != 3 || row[0].starts_with('-') {
                continue;
            }
            for token in backticked(&row[0]) {
                entries.push(Entry {
                    kind: "member",
                    key: format!("{name}.{}", call_name(token)),
                    returns: plain(&row[1]),
                    meaning: plain(&row[2]),
                });
            }
        }
    }
    entries
}

fn render(entries: &[Entry]) -> String {
    let mut text = format!("{NOTICE}\n");
    for entry in entries {
        text.push_str(&format!(
            "{}\t{}\t{}\t{}\n",
            entry.kind, entry.key, entry.returns, entry.meaning
        ));
    }
    text
}

#[test]
fn stdlib_hover_docs() {
    let doc = read_rel(STDLIB).unwrap_or_else(|error| panic!("read {STDLIB}: {error}"));
    let mut entries = builtin_entries(&doc);
    entries.extend(module_entries(&doc));
    let documented: BTreeSet<(String, String)> = entries
        .iter()
        .map(|e| (e.kind.to_string(), e.key.clone()))
        .collect();
    let mut wanted: Vec<(&str, String)> = doge_compiler::BUILTINS
        .iter()
        .map(|b| ("builtin", b.name.to_string()))
        .collect();
    for module in doge_compiler::MODULES {
        wanted.push(("module", module.name.to_string()));
        let members = module
            .funcs
            .iter()
            .map(|f| f.name)
            .chain(module.consts.iter().map(|(n, _)| *n));
        wanted.extend(members.map(|m| ("member", format!("{}.{m}", module.name))));
    }
    let missing: Vec<String> = wanted
        .into_iter()
        .filter(|(kind, key)| !documented.contains(&(kind.to_string(), key.clone())))
        .map(|(kind, key)| format!("no {kind} entry for `{key}`"))
        .collect();
    fail_unless(
        missing,
        &format!(
            "hover shows each builtin's row of the {STDLIB} `## Builtins` table, each module's \
             `### ` section lead, and each member's row of its `| Member | Returns | Meaning |` \
             table: add the missing rows"
        ),
    );

    let rendered = render(&entries);
    let current = read_rel(GENERATED).unwrap_or_default();
    if std::env::var_os("DOGE_BLESS").is_some() {
        std::fs::write(path(GENERATED), &rendered)
            .unwrap_or_else(|error| panic!("write {GENERATED}: {error}"));
        return;
    }
    assert!(
        current == rendered,
        "{GENERATED} is out of date with {STDLIB}; regenerate it with \
         `DOGE_BLESS=1 cargo test -p doge-guards --test hover_docs`"
    );
}
