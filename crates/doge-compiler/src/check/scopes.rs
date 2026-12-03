use super::*;

/// Every nested function defined directly in a body, with its name span:
/// crossing `if`/`for`/`while`/`pls` blocks but not another function's body.
pub(super) fn nested_funcs_with_span(body: &[Stmt]) -> Vec<(&str, Span)> {
    let mut out = Vec::new();
    collect_nested_funcs(body, &mut out);
    out
}

pub(super) fn nested_func_names(body: &[Stmt]) -> HashSet<String> {
    nested_funcs_with_span(body)
        .into_iter()
        .map(|(name, _)| name.to_string())
        .collect()
}

/// The variable-like bindings of one scope (`such`/`so` declarations, `for`
/// loop variables, `oh no` error names) with where each is first written,
/// crossing blocks but not another function's body. Nested-function names are
/// handled separately.
pub(super) fn collect_var_bindings(body: &[Stmt], out: &mut HashMap<String, Option<Span>>) {
    for stmt in body {
        for (name, span) in stmt_bindings(stmt) {
            out.entry(name.to_string()).or_insert(Some(span));
        }
        for_each_child_block(stmt, &mut |block| collect_var_bindings(block, out));
    }
}

/// The variable names one statement binds itself, each with where it is
/// written: not its blocks' bindings, and not a function, object, or import.
pub(super) fn stmt_bindings(stmt: &Stmt) -> Vec<(&str, Span)> {
    match stmt {
        Stmt::ConstDecl { name, span, .. } => vec![(name, *span)],
        Stmt::Decl {
            names,
            rest,
            name_spans,
            ..
        } => names
            .iter()
            .chain(rest)
            .map(String::as_str)
            .zip(name_spans.iter().copied())
            .collect(),
        Stmt::For {
            vars,
            rest,
            var_spans,
            ..
        } => vars
            .iter()
            .chain(rest)
            .map(String::as_str)
            .zip(var_spans.iter().copied())
            .collect(),
        Stmt::Try {
            err_name, err_span, ..
        } => vec![(err_name, *err_span)],
        _ => Vec::new(),
    }
}

pub(super) fn collect_nested_funcs<'a>(body: &'a [Stmt], out: &mut Vec<(&'a str, Span)>) {
    for stmt in body {
        if let Stmt::FuncDef { name, span, .. } = stmt {
            out.push((name, *span));
        }
        for_each_child_block(stmt, &mut |block| collect_nested_funcs(block, out));
    }
}
