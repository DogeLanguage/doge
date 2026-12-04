use super::*;
use crate::ast::{child_exprs, for_each_child_block, for_each_stmt_expr, FrameLayout, Res};
use crate::modules::single_file_program;

fn resolved(source: &str) -> (Script, FileNames) {
    let script = crate::parser::parse("test.doge", source).expect("parses");
    let mut program = single_file_program("test.doge", source, script).expect("loads");
    let file = program.files.remove(0);
    (file.script, file.names)
}

/// Every name use in `stmts`, in source order, nested bodies included.
fn uses(stmts: &[Stmt]) -> Vec<(String, Res)> {
    fn expr(e: &crate::ast::Expr, out: &mut Vec<(String, Res)>) {
        if let crate::ast::Expr::Ident { name, res, .. } = e {
            out.push((name.clone(), *res));
        }
        child_exprs(e).into_iter().for_each(|c| expr(c, out));
    }
    fn walk(stmts: &[Stmt], out: &mut Vec<(String, Res)>) {
        for stmt in stmts {
            for_each_stmt_expr(stmt, &mut |e| expr(e, out));
            for_each_child_block(stmt, &mut |block| walk(block, out));
            match stmt {
                Stmt::FuncDef { body, .. } => walk(body, out),
                Stmt::ObjDef { methods, .. } => walk(methods, out),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(stmts, &mut out);
    out
}

/// The resolution of every use of `name`, in source order.
fn res_of(stmts: &[Stmt], name: &str) -> Vec<Res> {
    uses(stmts)
        .into_iter()
        .filter(|(n, _)| n == name)
        .map(|(_, res)| res)
        .collect()
}

fn frame(stmt: &Stmt) -> &FrameLayout {
    match stmt {
        Stmt::FuncDef { frame, .. } => frame,
        other => panic!("not a function: {other:?}"),
    }
}

fn body(stmt: &Stmt) -> &[Stmt] {
    match stmt {
        Stmt::FuncDef { body, .. } => body,
        other => panic!("not a function: {other:?}"),
    }
}

fn locals(names: &[(&str, Res)]) -> Vec<(String, Res)> {
    names.iter().map(|(n, r)| (n.to_string(), *r)).collect()
}

#[test]
fn a_frame_holds_parameters_then_locals_and_cells_what_a_closure_captures() {
    let (script, _) = resolved(
        "such make much start, step:\n    such count = start\n    such unused = 0\n    such bump:\n        very count = count + step\n        return count\n    wow\n    return bump\nwow\nwow\n",
    );
    let outer = frame(&script.stmts[0]);
    assert_eq!(outer.binds, Res::Function(0));
    assert_eq!(outer.params, vec![Res::Local(0), Res::Cell(0)]);
    assert_eq!(
        outer.locals,
        locals(&[
            ("count", Res::Cell(1)),
            ("unused", Res::Local(1)),
            ("bump", Res::Cell(2))
        ])
    );
    assert_eq!((outer.values, outer.cells), (2, 3));

    let inner = &body(&script.stmts[0])[2];
    let layout = frame(inner);
    assert_eq!(layout.binds, Res::Cell(2));
    let captures: Vec<(&str, Res)> = layout
        .captures
        .iter()
        .map(|(n, r)| (n.as_str(), *r))
        .collect();
    assert_eq!(
        captures,
        vec![("count", Res::Cell(1)), ("step", Res::Cell(0))]
    );
    assert_eq!(res_of(body(inner), "count"), vec![Res::Cell(0); 3]);
    assert_eq!(res_of(body(inner), "step"), vec![Res::Cell(1)]);
}

#[test]
fn a_capture_passes_through_every_function_between() {
    let (script, _) = resolved(
        "such a much x:\n    such b:\n        such c:\n            return x\n        wow\n        return c\n    wow\n    return b\nwow\nwow\n",
    );
    let b = &body(&script.stmts[0])[0];
    let c = &body(b)[0];
    assert_eq!(frame(b).captures, vec![("x".to_string(), Res::Cell(0))]);
    assert_eq!(frame(c).captures, vec![("x".to_string(), Res::Cell(0))]);
    assert_eq!(res_of(body(c), "x"), vec![Res::Cell(0)]);
}

#[test]
fn a_method_binds_self_first_and_captures_nothing() {
    let (script, _) = resolved(
        "many Dog:\n    such speak much times:\n        such shout:\n            return self\n        wow\n        return times\n    wow\nwow\nwow\n",
    );
    let Stmt::ObjDef { methods, .. } = &script.stmts[0] else {
        panic!("an object");
    };
    let speak = frame(&methods[0]);
    assert_eq!(speak.binds, Res::Unresolved);
    assert_eq!(speak.params, vec![Res::Cell(0), Res::Local(0)]);
    let shout = frame(&body(&methods[0])[0]);
    assert_eq!(shout.captures, vec![("self".to_string(), Res::Cell(0))]);
}

#[test]
fn the_top_level_numbers_its_globals_and_names_each_kind() {
    let (script, names) = resolved(
        "so nerd\nmany Dog:\n    such speak:\n        return 1\n    wow\nwow\nsuch x = 1\nsuch f:\n    return x\nwow\nif x:\n    such g:\n        return 2\n    wow\nbark [x, f, g, len, Dog, nerd.pi]\nwow\n",
    );
    let global = |name: &str, function| GlobalSlot {
        name: name.to_string(),
        function,
    };
    assert_eq!(
        names.globals,
        vec![global("x", false), global("f", true), global("g", false)]
    );
    let last = &script.stmts[script.stmts.len() - 1..];
    let len_at = crate::BUILTINS
        .iter()
        .position(|b| b.name == "len")
        .expect("len") as u32;
    let found: Vec<Res> = uses(last).into_iter().map(|(_, res)| res).collect();
    assert_eq!(
        found,
        vec![
            Res::Global(0),
            Res::Function(1),
            Res::Global(2),
            Res::Builtin(len_at),
            Res::Class,
            Res::Module
        ]
    );
}

#[test]
fn a_builtin_named_global_reads_as_the_builtin_but_is_written_as_the_global() {
    let (script, _) = resolved("such len = 3\nbark len\nlen = 4\nlen -= 1\nlen += 1\nwow\n");
    let len_at = crate::BUILTINS
        .iter()
        .position(|b| b.name == "len")
        .expect("len") as u32;
    assert_eq!(
        res_of(&script.stmts, "len"),
        vec![
            Res::Builtin(len_at),
            Res::Global(0),
            Res::Global(0),
            Res::Global(0)
        ]
    );
}

#[test]
fn a_local_shadows_a_module_and_a_builtin() {
    let (script, _) = resolved(
        "so nerd\nsuch f much nerd, len:\n    return nerd + len\nwow\nbark nerd.pi\nwow\n",
    );
    assert_eq!(res_of(body(&script.stmts[1]), "nerd"), vec![Res::Local(0)]);
    assert_eq!(res_of(body(&script.stmts[1]), "len"), vec![Res::Local(1)]);
}

#[test]
fn an_interpolation_hole_resolves_like_any_expression() {
    let (script, names) = resolved("such n = 1\nbark \"{n} and {n + n}\"\nwow\n");
    assert_eq!(res_of(&script.stmts, "n"), vec![Res::Global(0); 3]);
    assert!(names.unknown.is_empty());
}

fn unknown_lines(source: &str) -> Vec<u32> {
    let (_, names) = resolved(source);
    let mut lines: Vec<u32> = names.unknown.keys().copied().collect();
    lines.sort();
    let starts: Vec<usize> = source.match_indices('\n').map(|(at, _)| at).collect();
    lines
        .iter()
        .map(|at| starts.iter().filter(|nl| **nl < *at as usize).count() as u32 + 1)
        .collect()
}

#[test]
fn the_top_level_uses_a_name_only_below_where_it_is_bound() {
    assert_eq!(unknown_lines("bark x\nsuch x = 1\nbark x\nwow\n"), vec![1]);
    assert_eq!(
        unknown_lines("f()\nsuch f:\n    return 1\nwow\nwow\n"),
        vec![1]
    );
}

#[test]
fn a_function_sees_the_top_level_but_a_nested_one_only_what_is_declared_above_it() {
    assert!(unknown_lines("such f:\n    return x\nwow\nsuch x = 1\nwow\n").is_empty());
    assert_eq!(
        unknown_lines(
            "such f:\n    such g:\n        return y\n    wow\n    such y = 1\n    return g\nwow\nwow\n"
        ),
        vec![3]
    );
}

#[test]
fn assigning_an_undeclared_builtin_name_is_unknown() {
    assert_eq!(unknown_lines("len = 5\nwow\n"), vec![1]);
    assert_eq!(unknown_lines("bark len\nwow\n"), Vec::<u32>::new());
}

#[test]
fn a_snippet_keeps_the_sessions_global_slots_and_numbers_its_own_after_them() {
    let session = SessionScope {
        globals: vec!["a".into()],
        global_slots: vec!["a".into(), "gone".into()],
        ..SessionScope::default()
    };
    let mut script =
        crate::parser::parse("repl.doge", "such b = a\nsuch gone = b\nwow\n").expect("parses");
    let names = resolve_snippet(&mut script, &session);
    let slots: Vec<&str> = names.globals.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(slots, vec!["a", "gone", "b"]);
    assert_eq!(res_of(&script.stmts, "a"), vec![Res::Global(0)]);
    assert_eq!(res_of(&script.stmts, "b"), vec![Res::Global(2)]);
    let Stmt::Decl { slots, .. } = &script.stmts[1] else {
        panic!("a declaration");
    };
    assert_eq!(slots, &vec![Res::Global(1)]);
}

#[test]
fn usage_counts_reads_writes_captures_and_imports() {
    let (script, names) = resolved(
        "so nerd\nso strings\nsuch f:\n    such read = 1\n    such written = 0\n    written = 2\n    such captured = 0\n    such g:\n        captured = 1\n    wow\n    return read + nerd.pi\nwow\nwow\n",
    );
    let Stmt::FuncDef { span, .. } = &script.stmts[2] else {
        panic!("a function");
    };
    let usage = &names.usage.frames[&span.start];
    let sorted = |set: &HashSet<String>| {
        let mut v: Vec<String> = set.iter().cloned().collect();
        v.sort();
        v
    };
    assert_eq!(sorted(&usage.read), vec!["captured", "read"]);
    assert_eq!(sorted(&usage.used), vec!["captured", "read", "written"]);
    assert_eq!(sorted(&names.usage.imports), vec!["nerd"]);
}

#[test]
fn top_level_uses_reach_into_nested_functions_and_skip_frame_names() {
    let (script, _) = resolved(
        "so nerd\nsuch total = 1\nmany Shibe:\n    such bark_twice:\n        return 2\n    wow\nwow\nsuch helper:\n    return 2\nwow\nsuch outer much len:\n    such seen = {total, len}\n    such inner:\n        return helper() + nerd.floor(seen.length()) + Shibe()\n    wow\n    return inner\nwow\nwow\n",
    );
    let uses: Vec<&str> = crate::ast::top_level_uses(body(&script.stmts[4]))
        .into_iter()
        .collect();
    assert_eq!(uses, vec!["Shibe", "helper", "nerd", "total"]);
}
