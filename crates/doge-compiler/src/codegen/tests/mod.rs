use super::*;
use crate::modules::ProgramFile;
use crate::parser::parse;

mod calls;
mod expr;
mod golden;
mod modules;
mod objects;
mod stmt;

fn gen(source: &str) -> String {
    let script = parse("examples/hello.doge", source).expect("parse should succeed");
    let program = crate::modules::single_file_program("examples/hello.doge", source, script)
        .expect("stdlib imports resolve");
    gen_program(&program)
}

fn gen_program(program: &Program) -> String {
    let diags = crate::check_program(program);
    if diags.has_errors() {
        panic!("test program should check clean:\n{}", diags.render());
    }
    generate_program(program)
}

/// A two-file program built by hand (no filesystem): `app.doge` (file 0) imports
/// `m.doge` (file 1) as `m`.
fn two_file_program(entry_src: &str, module_src: &str) -> Program {
    Program {
        files: vec![
            ProgramFile {
                file_id: 0,
                is_entry: true,
                name: "app".into(),
                path: "app.doge".into(),
                source: entry_src.into(),
                script: parse("app.doge", entry_src).unwrap(),
                stdlib_imports: vec![],
                user_imports: vec![("m".into(), 1)],
            },
            ProgramFile {
                file_id: 1,
                is_entry: false,
                name: "m".into(),
                path: "m.doge".into(),
                source: module_src.into(),
                script: parse("m.doge", module_src).unwrap(),
                stdlib_imports: vec![],
                user_imports: vec![],
            },
        ],
        init_order: vec![1],
    }
}
