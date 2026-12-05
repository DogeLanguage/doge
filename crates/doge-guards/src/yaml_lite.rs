//! A parser for the YAML subset GitHub workflow files use: block maps and lists, `- key: v` list
//! items, `|`/`>` block scalars, `[a, b]` flow lists, quoted scalars, and `#` comments.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Yaml {
    Map(Vec<(String, Yaml)>),
    List(Vec<Yaml>),
    Str(String),
    Null,
}

impl Yaml {
    pub fn get(&self, key: &str) -> Option<&Yaml> {
        match self {
            Yaml::Map(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Yaml::Str(text) => Some(text),
            _ => None,
        }
    }

    /// The scalar under `key` of a map.
    pub fn str_at(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(Yaml::as_str)
    }

    pub fn entries(&self) -> &[(String, Yaml)] {
        match self {
            Yaml::Map(entries) => entries,
            _ => &[],
        }
    }

    pub fn items(&self) -> &[Yaml] {
        match self {
            Yaml::List(items) => items,
            _ => &[],
        }
    }

    /// A scalar or a list of scalars, as a list of strings (`needs: a` and `needs: [a, b]` alike).
    pub fn strings(&self) -> Vec<String> {
        match self {
            Yaml::Str(text) => vec![text.clone()],
            Yaml::List(items) => items
                .iter()
                .filter_map(|item| item.as_str())
                .map(str::to_string)
                .collect(),
            _ => Vec::new(),
        }
    }
}

pub fn parse(text: &str) -> Yaml {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let mut i = 0;
    match next_significant(&lines, 0) {
        Some(first) => {
            let indent = indent_of(&lines[first]);
            parse_node(&mut lines, &mut i, indent)
        }
        None => Yaml::Null,
    }
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

fn is_significant(line: &str) -> bool {
    let trimmed = line.trim();
    !trimmed.is_empty() && !trimmed.starts_with('#')
}

fn next_significant(lines: &[String], from: usize) -> Option<usize> {
    (from..lines.len()).find(|&i| is_significant(&lines[i]))
}

fn is_list_item(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed == "-" || trimmed.starts_with("- ")
}

fn parse_node(lines: &mut [String], i: &mut usize, indent: usize) -> Yaml {
    match next_significant(lines, *i) {
        Some(at) if indent_of(&lines[at]) == indent && is_list_item(&lines[at]) => {
            parse_list(lines, i, indent)
        }
        Some(at) if indent_of(&lines[at]) == indent => parse_map(lines, i, indent),
        _ => Yaml::Null,
    }
}

fn parse_list(lines: &mut [String], i: &mut usize, indent: usize) -> Yaml {
    let mut items = Vec::new();
    while let Some(at) = next_significant(lines, *i) {
        if indent_of(&lines[at]) != indent || !is_list_item(&lines[at]) {
            break;
        }
        let after_dash = lines[at][indent + 1..].to_string();
        let content = after_dash.trim_start();
        if content.is_empty() {
            *i = at + 1;
            items.push(parse_child(lines, i, indent));
        } else if key_value(content).is_some() {
            let item_indent = indent + 1 + after_dash.len() - content.len();
            lines[at] = format!("{}{content}", " ".repeat(item_indent));
            *i = at;
            items.push(parse_map(lines, i, item_indent));
        } else {
            *i = at + 1;
            items.push(scalar(content));
        }
    }
    Yaml::List(items)
}

fn parse_map(lines: &mut [String], i: &mut usize, indent: usize) -> Yaml {
    let mut entries = Vec::new();
    while let Some(at) = next_significant(lines, *i) {
        if indent_of(&lines[at]) != indent || is_list_item(&lines[at]) {
            break;
        }
        let Some((key, rest)) = key_value(lines[at].trim()) else {
            break;
        };
        *i = at + 1;
        let value = match rest.as_str() {
            "" => parse_child(lines, i, indent),
            "|" | "|-" | "|+" | ">" | ">-" | ">+" => {
                block_scalar(lines, i, indent, rest.starts_with('>'))
            }
            _ => scalar(&rest),
        };
        entries.push((key, value));
    }
    Yaml::Map(entries)
}

/// The value nested under a `key:` or `-` line: deeper-indented, or a list at the same indent.
fn parse_child(lines: &mut [String], i: &mut usize, indent: usize) -> Yaml {
    match next_significant(lines, *i) {
        Some(at) if indent_of(&lines[at]) > indent => {
            let child_indent = indent_of(&lines[at]);
            parse_node(lines, i, child_indent)
        }
        Some(at) if indent_of(&lines[at]) == indent && is_list_item(&lines[at]) => {
            parse_list(lines, i, indent)
        }
        _ => Yaml::Null,
    }
}

fn block_scalar(lines: &[String], i: &mut usize, indent: usize, folded: bool) -> Yaml {
    let mut body: Vec<&str> = Vec::new();
    let mut body_indent = None;
    while *i < lines.len() {
        let line = &lines[*i];
        if line.trim().is_empty() {
            body.push("");
            *i += 1;
            continue;
        }
        if indent_of(line) <= indent {
            break;
        }
        let strip = *body_indent.get_or_insert(indent_of(line));
        body.push(line.get(strip..).unwrap_or(line.trim_start()));
        *i += 1;
    }
    while body.last() == Some(&"") {
        body.pop();
    }
    Yaml::Str(body.join(if folded { " " } else { "\n" }))
}

/// Splits `key: rest` (or `key:`) at the first `:` outside quotes that ends the key.
fn key_value(line: &str) -> Option<(String, String)> {
    let mut quote = None;
    for (at, c) in line.char_indices() {
        match (quote, c) {
            (Some(open), _) if c == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') if at == 0 => quote = Some(c),
            (None, ':') => {
                let rest = &line[at + 1..];
                if rest.is_empty() || rest.starts_with(' ') {
                    let key = unquote(line[..at].trim());
                    return Some((key, strip_comment(rest).trim().to_string()));
                }
            }
            _ => {}
        }
    }
    None
}

fn strip_comment(text: &str) -> &str {
    let mut quote = None;
    let mut previous = ' ';
    for (at, c) in text.char_indices() {
        match quote {
            Some(open) if c == open => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '#' && previous.is_whitespace() => return &text[..at],
            None => {}
        }
        previous = c;
    }
    text
}

fn unquote(text: &str) -> String {
    let text = text.trim();
    for quote in ['"', '\''] {
        if let Some(inner) = text.strip_prefix(quote).and_then(|t| t.strip_suffix(quote)) {
            return inner.to_string();
        }
    }
    text.to_string()
}

fn scalar(text: &str) -> Yaml {
    let text = strip_comment(text).trim();
    match text.strip_prefix('[').and_then(|t| t.strip_suffix(']')) {
        Some(inner) => Yaml::List(
            inner
                .split(',')
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(|item| Yaml::Str(unquote(item)))
                .collect(),
        ),
        None => Yaml::Str(unquote(text)),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub name: Option<String>,
    pub uses: Option<String>,
    pub run: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub id: String,
    pub name: Option<String>,
    pub needs: Vec<String>,
    /// Job-level `env:` variables with scalar values, in file order.
    pub env: Vec<(String, String)>,
    pub steps: Vec<Step>,
}

/// The jobs of a GitHub workflow, in file order.
pub fn jobs(workflow: &Yaml) -> Vec<Job> {
    let field = |node: &Yaml, key: &str| node.get(key).and_then(Yaml::as_str).map(str::to_string);
    workflow
        .get("jobs")
        .map(Yaml::entries)
        .unwrap_or_default()
        .iter()
        .map(|(id, job)| Job {
            id: id.clone(),
            name: field(job, "name"),
            needs: job.get("needs").map(Yaml::strings).unwrap_or_default(),
            env: job
                .get("env")
                .map(Yaml::entries)
                .unwrap_or_default()
                .iter()
                .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_string())))
                .collect(),
            steps: job
                .get("steps")
                .map(Yaml::items)
                .unwrap_or_default()
                .iter()
                .map(|step| Step {
                    name: field(step, "name"),
                    uses: field(step, "uses"),
                    run: field(step, "run"),
                })
                .collect(),
        })
        .collect()
}

/// Every `(job id, step)` of a workflow whose step runs `action` (`uses: <action>@<ref>`).
pub fn steps_using<'a>(workflow: &'a Yaml, action: &str) -> Vec<(&'a str, &'a Yaml)> {
    let runs_action = |step: &&Yaml| {
        step.str_at("uses")
            .and_then(|uses| uses.split_once('@'))
            .is_some_and(|(name, _)| name == action)
    };
    workflow
        .get("jobs")
        .map(Yaml::entries)
        .unwrap_or_default()
        .iter()
        .flat_map(|(id, job)| {
            job.get("steps")
                .map(Yaml::items)
                .unwrap_or_default()
                .iter()
                .filter(runs_action)
                .map(move |step| (id.as_str(), step))
        })
        .collect()
}

/// A step's `with: <key>` input.
pub fn step_input<'a>(step: &'a Yaml, key: &str) -> Option<&'a str> {
    step.get("with")?.str_at(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORKFLOW: &str = r#"name: CI

on:
  pull_request:
  push:
    branches: [main]

jobs:
  fmt:
    name: rustfmt # the job title
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - uses: dtolnay/rust-toolchain@stable
        with:
          components: rustfmt
      - run: cargo fmt --all --check

  build:
    needs: fmt
    env:
      # the toolchain
      RUSTUP_TOOLCHAIN: "1.86"
    steps:
      - name: Package
        run: |
          echo "a: b"
          tar -czf x

          echo done
  ci:
    if: always()
    needs:
      - fmt
      - build
    steps:
      - run: exit 1
"#;

    #[test]
    fn parses_nested_maps_flow_lists_and_nulls() {
        let doc = parse(WORKFLOW);
        assert_eq!(doc.get("name").and_then(Yaml::as_str), Some("CI"));
        let on = doc.get("on").expect("on");
        assert_eq!(on.get("pull_request"), Some(&Yaml::Null));
        let branches = on
            .get("push")
            .and_then(|p| p.get("branches"))
            .expect("branches");
        assert_eq!(branches.strings(), vec!["main"]);
    }

    #[test]
    fn jobs_read_ids_names_needs_uses_and_runs() {
        let jobs = jobs(&parse(WORKFLOW));
        let ids: Vec<&str> = jobs.iter().map(|j| j.id.as_str()).collect();
        assert_eq!(ids, vec!["fmt", "build", "ci"]);
        assert_eq!(jobs[0].name.as_deref(), Some("rustfmt"));
        assert_eq!(
            jobs[0].steps[1].uses.as_deref(),
            Some("dtolnay/rust-toolchain@stable")
        );
        assert_eq!(
            jobs[0].steps[2].run.as_deref(),
            Some("cargo fmt --all --check")
        );
        assert_eq!(jobs[1].needs, vec!["fmt"]);
        assert!(jobs[0].env.is_empty());
        assert_eq!(
            jobs[1].env,
            vec![("RUSTUP_TOOLCHAIN".to_string(), "1.86".to_string())]
        );
        assert_eq!(jobs[1].steps[0].name.as_deref(), Some("Package"));
        assert_eq!(
            jobs[1].steps[0].run.as_deref(),
            Some("echo \"a: b\"\ntar -czf x\n\necho done")
        );
        assert_eq!(jobs[2].needs, vec!["fmt", "build"]);
    }

    #[test]
    fn steps_using_finds_an_action_and_its_inputs() {
        let doc = parse(WORKFLOW);
        let steps = steps_using(&doc, "dtolnay/rust-toolchain");
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].0, "fmt");
        assert_eq!(step_input(steps[0].1, "components"), Some("rustfmt"));
        assert!(steps_using(&doc, "dtolnay").is_empty());
    }
}
