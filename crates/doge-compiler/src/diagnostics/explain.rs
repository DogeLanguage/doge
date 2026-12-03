/// The error index (`crates/doge-compiler/ERROR_INDEX.md`), built in so `doge
/// explain` needs no files beside the binary.
pub const ERROR_INDEX: &str = include_str!("../../ERROR_INDEX.md");

const ENTRY_HEADING: &str = "### ";

/// The error index entry for a diagnostic code (`E0301`, in any case) or a
/// runtime error kind (`ValueError`): its title line, then its text through the
/// end of the entry.
pub fn explain(query: &str) -> Option<String> {
    let query = query.trim();
    let mut lines = ERROR_INDEX.lines();
    let title = lines.find_map(|line| {
        let title = line.strip_prefix(ENTRY_HEADING)?;
        let key = title.split(':').next().unwrap_or(title);
        key.eq_ignore_ascii_case(query).then_some(title)
    })?;
    let mut entry = format!("{title}\n");
    for line in
        lines.take_while(|line| !line.starts_with("## ") && !line.starts_with(ENTRY_HEADING))
    {
        entry.push_str(line);
        entry.push('\n');
    }
    Some(format!("{}\n", entry.trim_end()))
}

/// Every entry key in the index, in order: the diagnostic codes, then the runtime
/// error kinds.
pub fn index_keys() -> Vec<&'static str> {
    ERROR_INDEX
        .lines()
        .filter_map(|line| line.strip_prefix(ENTRY_HEADING))
        .map(|title| title.split(':').next().unwrap_or(title))
        .collect()
}
