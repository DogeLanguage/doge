use std::collections::HashMap;
use std::path::PathBuf;

use super::*;

fn nav(source: &str) -> (Program, Navigation) {
    let program = crate::load("nav.doge", source).expect("the test program loads");
    let nav = Navigation::build(&program);
    (program, nav)
}

/// The byte offset of the `nth` (0-based) `needle` in `source`.
fn offset(source: &str, needle: &str, nth: usize) -> u32 {
    source
        .match_indices(needle)
        .nth(nth)
        .unwrap_or_else(|| panic!("{needle:?} #{nth} is in the source"))
        .0 as u32
}

fn symbol_at(nav: &Navigation, file: u32, at: u32) -> usize {
    match nav.at(file, at).map(|o| o.target) {
        Some(Target::Symbol(id)) => id,
        _ => panic!("a symbol at byte {at}"),
    }
}

fn reference_lines(nav: &Navigation, symbol: usize) -> Vec<u32> {
    nav.references(symbol).iter().map(|o| o.span.line).collect()
}

#[test]
fn a_local_shadows_the_global_of_the_same_name() {
    let source = "such x = 1\nsuch f much y:\n    such x = y\n    return x\nwow\nbark x\nwow\n";
    let (_, nav) = nav(source);
    let local = symbol_at(&nav, 0, offset(source, "x", 1));
    assert_eq!(reference_lines(&nav, local), vec![3, 4]);
    let global = symbol_at(&nav, 0, offset(source, "x", 0));
    assert_eq!(reference_lines(&nav, global), vec![1, 6]);
    let y = symbol_at(&nav, 0, offset(source, "y", 1));
    assert_eq!(nav.symbols[y].kind, SymbolKind::Parameter);
}

#[test]
fn a_builtin_named_global_shadows_the_builtin() {
    let source = "such len = 3\nbark len\nlen = 4\nwow\n";
    let (_, nav) = nav(source);
    let global = symbol_at(&nav, 0, offset(source, "len", 0));
    assert_eq!(reference_lines(&nav, global), vec![1, 2, 3]);
}

#[test]
fn destructuring_loop_and_caught_names_each_get_their_own_range() {
    let source = "such a, many rest = [1, 2]\nfor k, v in [[1, 2]]:\n    bark k + v\npls\n    bonk \"x\"\noh no err!\n    bark \"{err} {rest} {a}\"\nwow\n";
    let (_, nav) = nav(source);
    for name in ["a", "rest", "v", "err"] {
        let id = symbol_at(&nav, 0, offset(source, name, 0));
        assert_eq!(nav.symbols[id].name, name);
        assert_eq!(nav.references(id).len(), 2, "{name}");
    }
}

#[test]
fn methods_resolve_through_self_and_super_and_refuse_rename() {
    let source = "many Animal:\n    such speak:\n        return \"...\"\n    wow\nwow\nmany Shibe much Animal:\n    such speak:\n        return super.speak() + \"bork\"\n    wow\n    such twice:\n        return self.speak() + self.speak()\n    wow\nwow\nwow\n";
    let (_, nav) = nav(source);
    let parent_speak = symbol_at(&nav, 0, offset(source, "speak", 0));
    assert_eq!(reference_lines(&nav, parent_speak), vec![2, 8]);
    let child_speak = symbol_at(&nav, 0, offset(source, "speak", 1));
    assert_eq!(reference_lines(&nav, child_speak), vec![7, 11, 11]);
    assert!(nav.rename_refusal(child_speak).is_some());
    let animal = symbol_at(&nav, 0, offset(source, "Animal", 1));
    assert_eq!(nav.symbols[animal].kind, SymbolKind::Object);
    assert_eq!(reference_lines(&nav, animal), vec![1, 6]);
}

#[test]
fn rename_conflicts_name_the_problem() {
    let source = "such total = 1\nsuch count = 2\nsuch f:\n    such tally = 3\n    return total + tally\nwow\nwow\n";
    let (_, nav) = nav(source);
    let total = symbol_at(&nav, 0, offset(source, "total", 0));
    assert_eq!(
        nav.rename_conflict(total, "count").as_deref(),
        Some("count is already defined here")
    );
    assert_eq!(
        nav.rename_conflict(total, "tally").as_deref(),
        Some("the use on line 5 would then mean the other tally")
    );
    assert!(nav.rename_conflict(total, "wow").is_some());
    assert!(nav.rename_conflict(total, "len").is_some());
    assert_eq!(
        nav.rename_conflict(total, "Error").as_deref(),
        Some("Error is a built-in class")
    );
    assert!(nav.rename_conflict(total, "two words").is_some());
    assert!(nav.rename_conflict(total, "sum").is_some());
    assert_eq!(nav.rename_conflict(total, "summed"), None);
}

#[test]
fn a_parameter_and_a_local_shadow_the_global_of_the_same_name() {
    let source = "such total = 10\nsuch add much total:\n    return total + 1\nwow\nsuch report:\n    such total = 2\n    return total\nwow\nbark total\nwow\n";
    let (_, nav) = nav(source);
    let global = symbol_at(&nav, 0, offset(source, "total", 0));
    assert_eq!(reference_lines(&nav, global), vec![1, 9]);
    let param = symbol_at(&nav, 0, offset(source, "total", 1));
    assert_eq!(nav.symbols[param].kind, SymbolKind::Parameter);
    assert_eq!(reference_lines(&nav, param), vec![2, 3]);
    let local = symbol_at(&nav, 0, offset(source, "total", 3));
    assert_eq!(reference_lines(&nav, local), vec![6, 7]);
}

#[test]
fn nested_functions_of_the_same_name_stay_apart() {
    let source = "such outer:\n    such helper:\n        return 1\n    wow\n    return helper()\nwow\nsuch other:\n    such helper:\n        return 2\n    wow\n    such deeper:\n        return helper()\n    wow\n    return deeper()\nwow\nsuch helper:\n    return 3\nwow\nbark helper()\nwow\n";
    let (_, nav) = nav(source);
    let first = symbol_at(&nav, 0, offset(source, "helper", 0));
    assert_eq!(reference_lines(&nav, first), vec![2, 5]);
    let captured = symbol_at(&nav, 0, offset(source, "helper", 3));
    assert_eq!(reference_lines(&nav, captured), vec![8, 12]);
    let global = symbol_at(&nav, 0, offset(source, "helper", 5));
    assert_eq!(nav.symbols[global].kind, SymbolKind::Function);
    assert_eq!(reference_lines(&nav, global), vec![16, 19]);
}

#[test]
fn a_loop_variable_binds_where_its_loop_runs() {
    let source = "such i = 100\nsuch count much items:\n    such n = 0\n    for i in items:\n        n += i\n    return n + i\nwow\nfor i in [1]:\n    bark i\nbark i\nwow\n";
    let (_, nav) = nav(source);
    let local = symbol_at(&nav, 0, offset(source, "i", 2));
    assert_eq!(reference_lines(&nav, local), vec![4, 5, 6]);
    let global = symbol_at(&nav, 0, offset(source, "i", 0));
    assert_eq!(reference_lines(&nav, global), vec![1, 8, 9, 10]);
}

#[test]
fn a_method_and_a_free_function_of_the_same_name_stay_apart() {
    let source = "such speak:\n    return \"free\"\nwow\nmany Dog:\n    such speak:\n        return \"woof\"\n    wow\n    such both:\n        return self.speak() + speak()\n    wow\nwow\nbark speak()\nwow\n";
    let (_, nav) = nav(source);
    let free = symbol_at(&nav, 0, offset(source, "speak", 0));
    assert_eq!(reference_lines(&nav, free), vec![1, 9, 12]);
    let method = symbol_at(&nav, 0, offset(source, "speak", 1));
    assert_eq!(nav.symbols[method].kind, SymbolKind::Method);
    assert_eq!(reference_lines(&nav, method), vec![5, 9]);
}

#[test]
fn rename_refuses_to_capture_a_use_of_another_binding() {
    let source = "such total = 1\nsuch limit = 5\nsuch f much n:\n    return n + total\nwow\nsuch outer:\n    such count = 0\n    such inner:\n        return limit + count\n    wow\n    for k in [1]:\n        count += k\n    return inner()\nwow\nwow\n";
    let (_, nav) = nav(source);
    let n = symbol_at(&nav, 0, offset(source, "n", 0));
    assert_eq!(
        nav.rename_conflict(n, "total").as_deref(),
        Some("the use of total on line 4 would then mean the renamed n")
    );
    let count = symbol_at(&nav, 0, offset(source, "count", 0));
    assert_eq!(
        nav.rename_conflict(count, "limit").as_deref(),
        Some("the use of limit on line 9 would then mean the renamed count")
    );
    assert_eq!(
        nav.rename_conflict(count, "k").as_deref(),
        Some("k is already defined here")
    );
    assert_eq!(
        nav.rename_conflict(count, "inner").as_deref(),
        Some("inner is already defined here")
    );
    assert_eq!(nav.rename_conflict(count, "tally"), None);
    let inner = symbol_at(&nav, 0, offset(source, "inner", 0));
    assert_eq!(nav.rename_conflict(inner, "total"), None);
}

#[test]
fn highlights_mark_writes_and_reads_in_the_open_file() {
    let source = "such x = 1\nx = x + 1\nbark x\nbark len(\"ab\") + len(\"c\")\nwow\n";
    let (_, nav) = nav(source);
    let marks: Vec<(u32, bool)> = nav
        .highlights(0, offset(source, "x", 2))
        .iter()
        .map(|o| (o.span.line, o.write))
        .collect();
    assert_eq!(marks, vec![(1, true), (2, true), (2, false), (3, false)]);
    let builtin = nav.highlights(0, offset(source, "len", 1));
    assert_eq!(builtin.len(), 2);
}

#[test]
fn hover_shows_signatures_docs_and_stdlib_text() {
    let source = "so nerd\n# Says hello.\nsuch greet much name, mood = \"happy\", many rest:\n    return len(name) + nerd.sqrt(4)\nwow\ngreet(\"doge\", mood = \"sleepy\")\nwow\n";
    let (program, nav) = nav(source);
    let shown = |needle: &str, nth: usize| {
        let occurrence = nav
            .at(0, offset(source, needle, nth))
            .expect("an occurrence");
        hover(&program, &nav, occurrence).expect("a hover")
    };
    let greet = shown("greet", 1);
    assert!(
        greet.starts_with("```doge\nsuch greet much name, mood = \"happy\", many rest\n```"),
        "{greet}"
    );
    assert!(greet.ends_with("Says hello."), "{greet}");
    assert!(shown("len", 0).contains("character count of a Str"));
    let sqrt = shown("sqrt", 0);
    assert!(
        sqrt.starts_with("```doge\nnerd.sqrt(x)\n```\n\nreturns `Float`"),
        "{sqrt}"
    );
    assert!(shown("nerd", 1).contains("math"));
    assert!(shown("mood", 1).contains("a parameter of `greet`"));
}

#[test]
fn hover_on_a_builtin_error_class_shows_its_header_and_kind() {
    let source =
        "pls\n    bark 1\noh no err!\n    bark isa(err, KeyError)\n    bark isa(err, Error)\nwow\n";
    let (program, nav) = nav(source);
    let shown = |needle: &str, nth: usize| {
        let occurrence = nav
            .at(0, offset(source, needle, nth))
            .expect("an occurrence");
        hover(&program, &nav, occurrence).expect("a hover")
    };
    let key = shown("KeyError", 0);
    assert!(
        key.starts_with("```doge\nmany KeyError much Error:\n```\n\nA Dict has no entry"),
        "{key}"
    );
    assert!(shown("Error)", 1).starts_with("```doge\nmany Error:\n```\n\nThe root class"));
}

/// A project directory with `files` written into it, removed on drop.
struct Project(PathBuf);

impl Project {
    fn new(tag: &str, files: &[(&str, &str)]) -> Project {
        let root = std::env::temp_dir().join(format!("doge-navtest-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (name, text) in files {
            let path = root.join(name);
            std::fs::create_dir_all(path.parent().expect("a parent")).expect("mkdir");
            std::fs::write(path, text).expect("write a file");
        }
        Project(root)
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().into_owned()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn members_and_keyword_arguments_resolve_into_the_imported_file() {
    let on_disk = "such stale:\n    return 0\nwow\nwow\n";
    let utils = "such pad much text, width = 4:\n    return text\nwow\nmany Shibe:\n    such init much name:\n        self.name = name\n    wow\nwow\nwow\n";
    let main = "so utils\nbark utils.pad(\"x\", width = 2)\nsuch s = utils.Shibe(name = \"kabosu\")\nwow\n";
    let project = Project::new("members", &[("utils.doge", on_disk), ("main.doge", main)]);
    let overlay = HashMap::from([(
        std::fs::canonicalize(project.path("utils.doge")).expect("canonical"),
        utils.to_string(),
    )]);
    let entry = project.path("main.doge");
    let program = crate::load_program_with_overlay(&entry, main, Default::default(), &overlay)
        .expect("the project loads from the overlay");
    let nav = Navigation::build(&program);
    let pad = symbol_at(&nav, 0, offset(main, "pad", 0));
    assert_eq!(nav.symbols[pad].file_id, 1);
    assert!(nav.is_exported(pad));
    let files: Vec<u32> = nav.references(pad).iter().map(|o| o.file_id).collect();
    assert_eq!(files, vec![0, 1]);
    let width = symbol_at(&nav, 0, offset(main, "width", 0));
    assert_eq!(nav.symbols[width].kind, SymbolKind::Parameter);
    assert!(nav.is_exported(width));
    assert_eq!(nav.references(width).len(), 2);
    let name = symbol_at(&nav, 0, offset(main, "name", 0));
    assert!(
        nav.is_exported(name),
        "an init parameter is a constructor keyword"
    );
    let module = symbol_at(&nav, 0, offset(main, "utils", 1));
    assert!(matches!(
        nav.symbols[module].import,
        Some(ImportOf::File(1))
    ));
    assert!(nav.rename_refusal(module).is_some());
}

#[test]
fn an_imported_member_and_a_local_of_the_same_name_stay_apart() {
    let utils = "such pad much text:\n    return text\nwow\nwow\n";
    let main = "so utils\nsuch pad = \"-\"\nbark utils.pad(\"x\") + pad\nwow\n";
    let project = Project::new("shadow", &[("utils.doge", utils), ("main.doge", main)]);
    let program = crate::load(&project.path("main.doge"), main).expect("the project loads");
    let nav = Navigation::build(&program);
    let member = symbol_at(&nav, 0, offset(main, "pad", 1));
    assert_eq!(nav.symbols[member].file_id, 1);
    let files: Vec<u32> = nav.references(member).iter().map(|o| o.file_id).collect();
    assert_eq!(files, vec![0, 1]);
    let local = symbol_at(&nav, 0, offset(main, "pad", 2));
    assert_eq!(nav.symbols[local].file_id, 0);
    assert_eq!(reference_lines(&nav, local), vec![2, 3]);
}

#[test]
fn a_class_constant_resolves_through_its_module() {
    let shapes = "many Point:\n    so ORIGIN = 0\nwow\nmany Dot much Point:\nwow\nwow\n";
    let main = "so shapes\nbark shapes.Point.ORIGIN\nbark shapes.Dot.ORIGIN\nwow\n";
    let project = Project::new(
        "class-const",
        &[("shapes.doge", shapes), ("main.doge", main)],
    );
    let program = crate::load(&project.path("main.doge"), main).expect("the project loads");
    let nav = Navigation::build(&program);
    let origin = symbol_at(&nav, 0, offset(main, "ORIGIN", 0));
    assert_eq!(nav.symbols[origin].file_id, 1);
    assert_eq!(symbol_at(&nav, 0, offset(main, "ORIGIN", 1)), origin);
    let files: Vec<u32> = nav.references(origin).iter().map(|o| o.file_id).collect();
    assert_eq!(files, vec![0, 0, 1]);
}

#[test]
fn the_outline_nests_and_spans_whole_definitions() {
    let source = "so LIMIT = 3\nsuch count = 0\nsuch outer:\n    such inner:\n        return 1\n    wow\n    return inner()\nwow\nmany Shibe:\n    such speak:\n        bark \"bork\"\n    wow\nwow\nif true:\n    such later = 1\nwow\n";
    let script = crate::parse("o.doge", source).expect("parses");
    let items = outline("o.doge", source, &script);
    let names: Vec<(&str, SymbolKind)> = items.iter().map(|i| (i.name.as_str(), i.kind)).collect();
    assert_eq!(
        names,
        vec![
            ("LIMIT", SymbolKind::Constant),
            ("count", SymbolKind::Variable),
            ("outer", SymbolKind::Function),
            ("Shibe", SymbolKind::Object),
            ("later", SymbolKind::Variable),
        ]
    );
    let outer = &items[2];
    assert_eq!(outer.children[0].name, "inner");
    assert_eq!((outer.range.line, outer.range.end_line), (3, 8));
    assert_eq!((outer.name_span.col, outer.name_span.end_col), (6, 11));
    let shibe = &items[3];
    assert_eq!(shibe.children[0].kind, SymbolKind::Method);
    assert_eq!((shibe.range.line, shibe.range.end_line), (9, 13));
}

/// Every name use in a checked example resolves, and every occurrence spells
/// the name of what it resolves to: the binder scopes names as the checker does.
#[test]
fn every_name_in_the_examples_resolves() {
    let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut checked = 0;
    for entry in std::fs::read_dir(examples).expect("the examples directory") {
        let path = entry.expect("a directory entry").path();
        if path.extension().is_none_or(|ext| ext != "doge") {
            continue;
        }
        let name = path.to_string_lossy().into_owned();
        let source = std::fs::read_to_string(&path).expect("a readable example");
        let Ok(program) = crate::load(&name, &source) else {
            continue;
        };
        if crate::check_program(&program).has_errors() {
            continue;
        }
        checked += 1;
        let nav = Navigation::build(&program);
        for occurrence in &nav.occurrences {
            let file = &program.files[occurrence.file_id as usize];
            let text = &file.source[occurrence.span.start as usize..occurrence.span.end as usize];
            let expected = match occurrence.target {
                Target::Symbol(id) if nav.symbols[id].kind == SymbolKind::Module => continue,
                Target::Symbol(id) => nav.symbols[id].name.as_str(),
                Target::Builtin(builtin) => builtin.name,
                Target::BuiltinClass(name) => name,
                Target::StdlibMember(_, member) => member,
                Target::Module(ImportOf::Stdlib(module)) => module.name,
                Target::Module(ImportOf::File(target)) => {
                    let path = std::path::Path::new(&program.files[target as usize].path);
                    path.file_stem()
                        .and_then(|stem| stem.to_str())
                        .unwrap_or_default()
                }
            };
            assert_eq!(text, expected, "{}:{}", file.path, occurrence.span.line);
        }
        for file in &program.files {
            let tokens = crate::lexer::lex(&file.path, &file.source).tokens;
            for (at, token) in tokens.iter().enumerate() {
                let crate::token::TokenKind::Ident(ident) = &token.kind else {
                    continue;
                };
                let after_dot = at > 0 && tokens[at - 1].kind == crate::token::TokenKind::Dot;
                let before_eq = tokens
                    .get(at + 1)
                    .is_some_and(|next| next.kind == crate::token::TokenKind::Eq);
                if after_dot || before_eq || ident == "self" {
                    continue;
                }
                assert!(
                    nav.at(file.file_id, token.span.start).is_some(),
                    "{}:{}: `{ident}` resolves to nothing",
                    file.path,
                    token.span.line
                );
            }
        }
    }
    assert!(checked > 50, "only {checked} examples checked");
}

#[test]
fn lambda_parameters_and_comprehension_variables_are_their_own_symbols() {
    let source = "such dog = 1\nsuch f = much dog, many pups: dog + len(pups)\nbark [dog * 2 for dog in [dog]]\nbark f(dog)\nwow\n";
    let (program, nav) = nav(source);
    let global = symbol_at(&nav, 0, offset(source, "dog", 0));
    assert_eq!(reference_lines(&nav, global), vec![1, 3, 4]);
    let param = symbol_at(&nav, 0, offset(source, "dog", 1));
    assert_eq!(nav.symbols[param].kind, SymbolKind::Parameter);
    assert_eq!(nav.references(param).len(), 2);
    let pups = symbol_at(&nav, 0, offset(source, "pups", 1));
    assert_eq!(nav.symbols[pups].span.start, offset(source, "pups", 0));
    let item = symbol_at(&nav, 0, offset(source, "dog", 3));
    assert_eq!(nav.symbols[item].kind, SymbolKind::Variable);
    let item_uses: Vec<u32> = nav.references(item).iter().map(|o| o.span.start).collect();
    assert_eq!(
        item_uses,
        vec![offset(source, "dog", 3), offset(source, "dog", 4)]
    );
    let shown = hover(
        &program,
        &nav,
        nav.at(0, offset(source, "dog", 1)).expect("a use"),
    );
    assert!(shown.is_some_and(|text| text.contains("a parameter of a `much` function")));
    let f = symbol_at(&nav, 0, offset(source, "f", 0));
    assert_eq!(nav.symbols[f].detail, "such f = much dog, many pups: …");
}

#[test]
fn an_alias_is_the_import_and_renames_while_the_module_name_does_not() {
    let source = "so nerd aka n\nbark n.sqrt(4)\nbark n.pi\nwow\n";
    let (program, nav) = nav(source);
    let alias = symbol_at(&nav, 0, offset(source, "n", 2));
    assert_eq!(nav.symbols[alias].name, "n");
    assert_eq!(reference_lines(&nav, alias), vec![1, 2, 3]);
    assert!(nav.rename_refusal(alias).is_none());
    let module = nav.at(0, offset(source, "nerd", 0)).map(|o| o.target);
    assert!(matches!(module, Some(Target::Module(ImportOf::Stdlib(m))) if m.name == "nerd"));
    let occurrence = nav
        .at(0, offset(source, "nerd", 0))
        .expect("the module name resolves");
    let text = hover(&program, &nav, occurrence).expect("the module name hovers");
    assert!(text.contains("so nerd"), "{text}");
}

#[test]
fn a_class_constant_resolves_through_its_class_and_self() {
    let source = "many P:\n    so ORIGIN = 0\n    such at:\n        return self.ORIGIN\n    wow\nwow\nmany Q much P:\nwow\nbark P.ORIGIN + Q.ORIGIN\nwow\n";
    let (program, nav) = nav(source);
    let origin = symbol_at(&nav, 0, offset(source, "ORIGIN", 0));
    assert_eq!(nav.symbols[origin].kind, SymbolKind::Constant);
    assert_eq!(reference_lines(&nav, origin), vec![2, 4, 9, 9]);
    assert!(nav.rename_refusal(origin).is_some());
    let occurrence = nav
        .at(0, offset(source, "ORIGIN", 2))
        .expect("P.ORIGIN resolves");
    let text = hover(&program, &nav, occurrence).expect("a constant hovers");
    assert!(
        text.contains("so ORIGIN = 0") && text.contains("a constant of `P`"),
        "{text}"
    );
}
