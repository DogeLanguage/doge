use super::*;

/// Every nested function defined directly in a body, with its name span:
/// crossing `if`/`for`/`while`/`pls` blocks but not another function's body.
pub(super) fn nested_funcs_with_span(body: &[Stmt]) -> Vec<(&str, Span)> {
    let mut out = Vec::new();
    collect_nested_funcs(body, &mut out);
    out
}

/// The variable-like bindings of one scope (`such`/`so` declarations, `for`
/// loop variables, `oh no` error names) with where each is first written,
/// crossing blocks but not another function's body. Nested-function names are
/// handled separately.
pub(super) fn collect_var_bindings(body: &[Stmt], out: &mut HashMap<String, Option<Span>>) {
    for stmt in body {
        for (name, span) in crate::ast::stmt_bindings(stmt) {
            out.entry(name.to_string()).or_insert(Some(span));
        }
        for_each_child_block(stmt, &mut |block| collect_var_bindings(block, out));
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
