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
        cell: false,
        scoped: false,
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
fn a_builtin_named_global_shadows_the_builtin_in_the_whole_file() {
    let (script, _) =
        resolved("bark len\nsuch len = 3\nbark len\nlen -= 1\nsuch f:\n    return len\nwow\nwow\n");
    assert_eq!(res_of(&script.stmts, "len"), vec![Res::Global(0); 4]);
}

#[test]
fn a_builtin_named_loop_variable_or_error_name_hides_the_builtin_only_in_its_block() {
    let (script, _) = resolved(
        "such f much xs:\n    such n = len(xs)\n    for len in [1]:\n        bark len\n    such g = much: len(xs)\n    return len(xs) + n + g()\nwow\nfor max in [7]:\n    bark max\nbark max([1, 9])\npls\n    bonk \"a\"\noh no sum!\n    bark sum\nsuch h:\n    return sum([max(1, 2)])\nwow\nwow\n",
    );
    let shape = |name: &str| -> Vec<&'static str> {
        res_of(&script.stmts, name)
            .into_iter()
            .map(|res| match res {
                Res::Builtin(_) => "builtin",
                Res::Local(_) | Res::Cell(_) | Res::Global(_) | Res::GlobalCell(_) => "binding",
                other => panic!("{name} resolved to {other:?}"),
            })
            .collect()
    };
    assert_eq!(shape("len"), ["builtin", "binding", "builtin", "builtin"]);
    assert_eq!(shape("max"), ["binding", "builtin", "builtin"]);
    assert_eq!(shape("sum"), ["binding", "builtin"]);
}
#[test]
fn a_top_level_loop_variable_is_a_global_only_inside_its_loop() {
    let (script, names) =
        resolved("for i in [1]:\n    such seen = i\nsuch f:\n    return seen\nwow\nwow\n");
    let slots: Vec<(&str, bool)> = names
        .globals
        .iter()
        .map(|g| (g.name.as_str(), g.scoped))
        .collect();
    assert_eq!(slots, vec![("i", true), ("seen", false), ("f", false)]);
    assert_eq!(res_of(body(&script.stmts[1]), "seen"), vec![Res::Global(1)]);
    assert!(unknown_lines("for i in [1]:\n    bark i\nbark i\nwow\n") == vec![3]);
}

#[test]
fn a_function_in_a_top_level_loop_captures_that_pass_s_names_as_global_cells() {
    let (script, names) = resolved(
        "such total = 0\nfor k in [1]:\n    such j = k\n    such h:\n        return k + j + total\n    wow\nwow\n",
    );
    let cells: Vec<&str> = names
        .globals
        .iter()
        .filter(|g| g.cell)
        .map(|g| g.name.as_str())
        .collect();
    assert_eq!(cells, vec!["k", "j"]);
    let Stmt::For { body: looped, .. } = &script.stmts[1] else {
        panic!("a for loop");
    };
    let layout = frame(&looped[1]);
    let captured: Vec<(&str, Res)> = layout
        .captures
        .iter()
        .map(|(name, at)| (name.as_str(), *at))
        .collect();
    assert_eq!(
        captured,
        vec![("j", Res::GlobalCell(2)), ("k", Res::GlobalCell(1))]
    );
    assert_eq!(res_of(body(&looped[1]), "total"), vec![Res::Global(0)]);
}

#[test]
fn a_loop_renews_the_cells_its_body_declares() {
    let (script, _) = resolved(
        "such f:\n    such fs = []\n    for k in [1]:\n        such j = k\n        such h:\n            return j\n        wow\n        fs.append(h)\n    return fs\nwow\nwow\n",
    );
    let Stmt::For { fresh, .. } = &body(&script.stmts[0])[1] else {
        panic!("a for loop");
    };
    let names: Vec<&str> = fresh.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, vec!["j", "h"]);
}

#[test]
fn a_recursive_closure_reaches_itself_through_its_own_frame() {
    let (script, _) = resolved(
        "such f:\n    such rec much n:\n        return rec(n - 1)\n    wow\n    return rec\nwow\nwow\n",
    );
    let rec = &body(&script.stmts[0])[0];
    assert!(frame(rec).captures.is_empty());
    assert_eq!(frame(rec).itself, Res::Local(1));
    assert_eq!(res_of(body(rec), "rec"), vec![Res::Local(1)]);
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

/// The frame of each lambda and comprehension in `stmts`, outermost first.
fn scope_frames(stmts: &[Stmt]) -> Vec<FrameLayout> {
    let mut out = Vec::new();
    crate::ast::for_each_expr(stmts, &mut |expr| match expr {
        crate::ast::Expr::Lambda { frame, .. } | crate::ast::Expr::Comprehension { frame, .. } => {
            out.push((**frame).clone())
        }
        _ => {}
    });
    out
}

#[test]
fn a_comprehension_binds_its_variables_in_a_frame_of_its_own() {
    let (script, names) = resolved("such x = 5\nbark [x * 2 for x in [1]]\nbark x\nwow\n");
    assert_eq!(
        res_of(&script.stmts, "x"),
        vec![Res::Local(0), Res::Global(0)]
    );
    let frames = scope_frames(&script.stmts);
    assert_eq!(frames[0].locals, locals(&[("x", Res::Local(0))]));
    assert_eq!(names.globals.len(), 1);
}

#[test]
fn a_comprehension_s_first_iterable_is_read_around_it() {
    let (script, _) = resolved("such f much x:\n    return [x for x in x if x]\nwow\nwow\n");
    assert_eq!(
        res_of(body(&script.stmts[0]), "x"),
        vec![Res::Local(0), Res::Local(0), Res::Local(0)]
    );
    assert_eq!(frame(&script.stmts[0]).params, vec![Res::Local(0)]);
}

#[test]
fn a_lambda_captures_a_comprehension_variable_as_a_fresh_cell() {
    let (script, _) = resolved("such fs = [much: i for i in range(3)]\nwow\n");
    let frames = scope_frames(&script.stmts);
    assert_eq!(frames[0].locals, locals(&[("i", Res::Cell(0))]));
    assert_eq!(frames[1].captures, vec![("i".to_string(), Res::Cell(0))]);
}

#[test]
fn a_local_a_comprehension_or_lambda_reads_is_a_cell_it_captures() {
    let (script, _) = resolved(
        "such f much k, n:\n    such g = much x: x + n\n    return [k * y for y in [1]]\nwow\nwow\n",
    );
    let outer = frame(&script.stmts[0]);
    assert_eq!(outer.params, vec![Res::Cell(0), Res::Cell(1)]);
    let frames = scope_frames(body(&script.stmts[0]));
    assert_eq!(frames[0].params, vec![Res::Local(0)]);
    assert_eq!(frames[0].captures, vec![("n".to_string(), Res::Cell(1))]);
    assert_eq!(frames[1].captures, vec![("k".to_string(), Res::Cell(0))]);
}

#[test]
fn a_lambda_made_in_a_top_level_loop_keeps_that_pass_s_variable() {
    let (script, names) = resolved(
        "such fs = []\nfor i in range(2):\n    fs.append(much: i)\nsuch sq = [i * i for i in range(2)]\nwow\n",
    );
    let loop_var = names.global_slot("i").expect("a global");
    assert!(names.globals[loop_var as usize].cell);
    let frames = scope_frames(&script.stmts);
    assert_eq!(
        frames[0].captures,
        vec![("i".to_string(), Res::GlobalCell(loop_var))]
    );
    assert_eq!(frames[1].locals, locals(&[("i", Res::Local(0))]));
}
