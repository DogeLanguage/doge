use super::*;
use crate::modules::ProgramFile;
use crate::parser::parse;
use crate::resolve::FileNames;

mod calls;
mod expr;
mod golden;
mod modules;
mod objects;
mod shape;
mod stmt;

/// The generated program without its site markers, for tests about shape; the
/// golden tests read [`gen_with_sites`].
fn gen(source: &str) -> String {
    unsited(&gen_with_sites(source))
}

fn gen_with_sites(source: &str) -> String {
    let script = parse("examples/hello.doge", source).expect("parse should succeed");
    let program = crate::modules::single_file_program("examples/hello.doge", source, script)
        .expect("stdlib imports resolve");
    generate_checked(&program)
}

fn gen_program(program: &Program) -> String {
    unsited(&generate_checked(program))
}

fn generate_checked(program: &Program) -> String {
    let diags = crate::check_program(program);
    if diags.has_errors() {
        panic!("test program should check clean:\n{}", diags.render());
    }
    generate_program(program)
}

/// `out` with every `.at(&SITES[n])` and `.at(SITES[n].clone())` removed.
fn unsited(out: &str) -> String {
    let mut kept = String::with_capacity(out.len());
    let mut rest = out;
    while let Some(at) = rest.find(".at(") {
        kept.push_str(&rest[..at]);
        let tail = &rest[at..];
        if !(tail.starts_with(".at(&SITES[") || tail.starts_with(".at(SITES[")) {
            kept.push_str(".at(");
            rest = &tail[".at(".len()..];
            continue;
        }
        let close = tail.find(']').expect("a site index closes") + 1;
        let marker_end = [")", ".clone())"]
            .iter()
            .find(|end| tail[close..].starts_with(*end))
            .map(|end| close + end.len())
            .expect("a site marker closes");
        rest = &tail[marker_end..];
    }
    kept.push_str(rest);
    kept
}

/// A two-file program built by hand (no filesystem): `app.doge` (file 0) imports
/// `m.doge` (file 1) as `m`.
fn two_file_program(entry_src: &str, module_src: &str) -> Program {
    Program::resolved(
        vec![
            ProgramFile {
                file_id: 0,
                is_entry: true,
                from_git: false,
                name: "app".into(),
                path: "app.doge".into(),
                shown_path: "app.doge".into(),
                source: entry_src.into(),
                script: parse("app.doge", entry_src).unwrap(),
                names: FileNames::default(),
                stdlib_imports: vec![],
                user_imports: vec![("m".into(), 1)],
            },
            ProgramFile {
                file_id: 1,
                is_entry: false,
                from_git: false,
                name: "m".into(),
                path: "m.doge".into(),
                shown_path: "m.doge".into(),
                source: module_src.into(),
                script: parse("m.doge", module_src).unwrap(),
                names: FileNames::default(),
                stdlib_imports: vec![],
                user_imports: vec![],
            },
        ],
        vec![1],
    )
}

/// How codegen writes the call shape of a native's table entry into its
/// `Signature`.
fn call_shape(hint: &str) -> String {
    format!("shape: Some(\"{}\")", crate::codegen::escape_str(hint))
}
