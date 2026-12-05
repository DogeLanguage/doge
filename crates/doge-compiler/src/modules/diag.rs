use super::*;

use crate::diagnostics::{codes, Code};

pub(super) fn diag(
    code: Code,
    path: &str,
    source: &str,
    span: Span,
    message: impl Into<String>,
) -> Diagnostic {
    let lines = crate::diagnostics::split_source_lines(source);
    Diagnostic::at(code, path, &lines, span, message)
}

/// The "doge has no module named X" diagnostic for the stdlib-only path (used by
/// `single_file_program`), nudging `math` toward `nerd`.
pub(crate) fn unknown_stdlib_module(
    path: &str,
    source: &str,
    name: &str,
    span: Span,
) -> Diagnostic {
    let hint = close_module(name).unwrap_or_else(|| format!("modules: {}", stdlib::module_names()));
    diag(
        codes::IMPORT_UNKNOWN,
        path,
        source,
        span,
        format!("doge has no module named {name}"),
    )
    .with_hint(hint)
}

/// The stdlib module an unknown import most likely meant: `nerd` for `math`,
/// else a near miss of a module name.
fn close_module(name: &str) -> Option<String> {
    if name == "math" {
        return Some("much math? such nerd: write so nerd".to_string());
    }
    let close = crate::diagnostics::best_match(name, stdlib::MODULES.iter().map(|m| m.name))?;
    Some(format!("did you mean so {close}?"))
}

/// The "no such module, and no file for it either" diagnostic for a user import
/// whose `<name>.doge` is not next to the importing file.
pub(super) fn missing_module_diag(path: &str, source: &str, name: &str, span: Span) -> Diagnostic {
    let hint = close_module(name).unwrap_or_else(|| {
        format!(
            "make {name}.doge next to this file, or import a stdlib module ({})",
            stdlib::module_names()
        )
    });
    diag(
        codes::IMPORT_UNKNOWN,
        path,
        source,
        span,
        format!("doge has no module named {name}"),
    )
    .with_hint(hint)
}

/// The "no file at this path" diagnostic for a string-path import whose target
/// is not on disk, relative to the importing file.
pub(super) fn missing_path_module_diag(
    path: &str,
    source: &str,
    raw: &str,
    target: &Path,
    span: Span,
) -> Diagnostic {
    diag(
        codes::IMPORT_UNKNOWN,
        path,
        source,
        span,
        format!("doge found no file at {raw}"),
    )
    .with_hint(format!(
        "paths are relative to this file, so doge looked at {}",
        target.display()
    ))
}

/// A module (or the entry itself) importing the entry script back. The entry
/// holds loose top-level statements that run, so it can never be imported.
pub(super) fn entry_import_diag(path: &str, source: &str, span: Span) -> Diagnostic {
    diag(codes::IMPORT_ENTRY,
        path,
        source,
        span,
        "this import points back at the main script, which is not a module",
    )
    .with_hint("only modules (definitions-only files) can be imported, so split the shared code into its own file")
}

pub(super) fn read_error_diag(
    path: &str,
    source: &str,
    name: &str,
    target: &Path,
    err: &std::io::Error,
    span: Span,
) -> Diagnostic {
    let (cause, fix) = crate::diagnostics::read_problem(target, err);
    diag(
        codes::IMPORT_UNREADABLE,
        path,
        source,
        span,
        format!("doge found {name}.doge but could not read it: {cause}"),
    )
    .with_hint(format!("{fix}: {}", target.display()))
}

/// A user file whose name collides with a stdlib module: the import would always
/// mean the stdlib, so the file can never be reached.
pub(super) fn shadow_diag(
    path: &str,
    source: &str,
    name: &str,
    raw: Option<&str>,
    span: Span,
) -> Diagnostic {
    let raw = raw.unwrap_or_default();
    diag(
        codes::IMPORT_SHADOWS_STDLIB,
        path,
        source,
        span,
        format!("{name}.doge would bind the name of the built-in module {name}"),
    )
    .with_hint(format!("name it with aka: so \"{raw}\" aka my_{name}"))
}

/// An `aka` alias that takes a built-in module's name.
pub(super) fn alias_reserved_diag(path: &str, source: &str, alias: &str, span: Span) -> Diagnostic {
    diag(
        codes::ALIAS_RESERVED,
        path,
        source,
        span,
        format!("{alias} is a built-in module's name, so it cannot name an alias"),
    )
    .with_hint(format!("pick another name: aka my_{alias}"))
}

/// A module the file already imports under another name.
pub(super) fn import_twice_diag(
    path: &str,
    source: &str,
    (module, first): (&str, &str),
    first_line: u32,
    span: Span,
) -> Diagnostic {
    let named = if first == module {
        String::new()
    } else {
        format!(" (as {first})")
    };
    diag(
        codes::IMPORT_TWICE,
        path,
        source,
        span,
        format!("{module} is already imported on line {first_line}{named}"),
    )
    .with_hint(format!("use one name for it: {first}"))
}

/// A name that is both a declared dependency and a sibling `<name>.doge`: the
/// import can't mean both, so the ambiguity must be resolved by renaming one.
pub(super) fn dep_conflict_diag(path: &str, source: &str, name: &str, span: Span) -> Diagnostic {
    diag(
        codes::IMPORT_AMBIGUOUS,
        path,
        source,
        span,
        format!("{name} is both a declared dependency and a file {name}.doge here"),
    )
    .with_hint(format!(
        "rename one: a dependency and a sibling module can't share the name {name}"
    ))
}

/// A circular import: `active` is the chain of modules currently being loaded,
/// and `name` closes the loop back onto one of them.
pub(super) fn cycle_diag(
    path: &str,
    source: &str,
    active: &[String],
    name: &str,
    span: Span,
) -> Diagnostic {
    let start = active.iter().position(|m| m == name).unwrap_or(0);
    let mut chain: Vec<&str> = active[start..].iter().map(String::as_str).collect();
    chain.push(name);
    diag(
        codes::IMPORT_CYCLE,
        path,
        source,
        span,
        format!("import cycle: {}", chain.join(" → ")),
    )
    .with_hint("break the loop: one of these imports has to go")
}
