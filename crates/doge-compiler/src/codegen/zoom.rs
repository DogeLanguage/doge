//! The `ZOOM` table `pack.zoom` follows to copy only the globals a pup's code can
//! reach (`doge_runtime::ZoomTable`): what every function arm and class names
//! directly, resolved here because the names are known at compile time.

use std::collections::{BTreeSet, HashMap};

use super::analysis::{Analysis, ArmSpec, FnInfo};
use super::names::field_name;
use super::program::EnvField;
use crate::ast::{class_const_key, top_level_uses, FuncDefRef, Stmt};
use crate::modules::Program;
use crate::symbols::ProgramIndex;

/// What one function's or class's code names directly, as `Reach` fields.
#[derive(Default)]
struct Names {
    globals: BTreeSet<usize>,
    functions: BTreeSet<u32>,
    classes: BTreeSet<u32>,
    receives: bool,
}

impl Names {
    fn literal(&self) -> String {
        let list = |items: Vec<String>| items.join(", ");
        format!(
            "Reach {{ globals: &[{}], functions: &[{}], classes: &[{}], receives: {} }}",
            list(self.globals.iter().map(usize::to_string).collect()),
            list(self.functions.iter().map(u32::to_string).collect()),
            list(self.classes.iter().map(u32::to_string).collect()),
            self.receives
        )
    }
}

struct Resolver<'a> {
    index: &'a ProgramIndex,
    analysis: &'a Analysis,
    fields: HashMap<&'a str, usize>,
}

impl Resolver<'_> {
    /// Adds what `name`, free in code of file `file_id`, refers to.
    fn name(&self, file_id: u32, name: &str, out: &mut Names) {
        if let Some(&at) = self.fields.get(field_name(file_id, name).as_str()) {
            out.globals.insert(at);
        } else if let Some(&id) = self.analysis.top_func_ids.get(&(file_id, name.to_string())) {
            out.functions.insert(id);
        } else if let Some(class) = self.index.class_in(file_id, name) {
            out.classes.insert(class.id);
        } else if let Some(&module) = self.index.file(file_id).user_imports.get(name) {
            self.module(module, out);
        } else if let Some(module) = self.index.file(file_id).stdlib_imports.get(name) {
            out.receives |= module.name == "pack";
        }
    }

    /// A module named in code reaches all of it: its constants, functions, and
    /// classes.
    fn module(&self, module: u32, out: &mut Names) {
        for name in &self.index.file(module).consts {
            self.name(module, name, out);
        }
        for ((file_id, _), &id) in &self.analysis.top_func_ids {
            if *file_id == module {
                out.functions.insert(id);
            }
        }
        for class in self.index.classes.iter().filter(|c| c.file_id == module) {
            out.classes.insert(class.id);
        }
    }

    fn body(&self, info: &FnInfo, out: &mut Names) {
        for name in top_level_uses(&info.body) {
            self.name(info.file_id, name, out);
        }
    }
}

/// `ZOOM` and `zoom_globals`, the counterpart of `pup_entry`'s field order.
pub(super) fn emit_zoom_table(
    program: &Program,
    index: &ProgramIndex,
    analysis: &Analysis,
    env_fields: &[EnvField],
) -> String {
    let resolver = Resolver {
        index,
        analysis,
        fields: env_fields
            .iter()
            .enumerate()
            .map(|(at, field)| (field.name.as_str(), at))
            .collect(),
    };
    let by_id: HashMap<u32, &FnInfo> = analysis
        .fn_info
        .values()
        .filter_map(|info| info.fn_id.map(|id| (id, info)))
        .collect();
    let functions: Vec<String> = analysis
        .registry
        .iter()
        .enumerate()
        .map(|(id, arm)| {
            let mut names = Names::default();
            match arm {
                ArmSpec::Ctor { file_id, name } => {
                    if let Some(class) = index.class_in(*file_id, name) {
                        names.classes.insert(class.id);
                    }
                }
                ArmSpec::TopFunc { .. } | ArmSpec::Closure { .. } => {
                    if let Some(info) = u32::try_from(id).ok().and_then(|id| by_id.get(&id)) {
                        resolver.body(info, &mut names);
                    }
                }
                ArmSpec::Native { .. } => {}
            }
            names.literal()
        })
        .collect();
    let classes: Vec<String> = index
        .classes
        .iter()
        .map(|class| {
            let mut names = Names::default();
            names.classes.extend(class.parent);
            for constant in &class.consts {
                let key = class_const_key(&class.name, constant);
                resolver.name(class.file_id, &key, &mut names);
            }
            for def in class_methods(program, class.file_id, &class.name) {
                if let Some(info) = analysis.fn_info.get(&(class.file_id, def.span)) {
                    resolver.body(info, &mut names);
                }
            }
            names.literal()
        })
        .collect();
    let names: Vec<String> = env_fields
        .iter()
        .map(|field| format!("{:?}", field.shown))
        .collect();

    let mut out = String::new();
    out.push_str(&format!(
        "\nstatic ZOOM_NAMES: &[&str] = &[{}];\n",
        names.join(", ")
    ));
    out.push_str(&format!(
        "static ZOOM_FUNCTIONS: &[Reach<'static>] = &[\n    {}\n];\n",
        functions.join(",\n    ")
    ));
    out.push_str(&format!(
        "static ZOOM_CLASSES: &[Reach<'static>] = &[\n    {}\n];\n",
        classes.join(",\n    ")
    ));
    out.push_str(
        "static ZOOM: ZoomTable<'static> = ZoomTable { names: ZOOM_NAMES, functions: ZOOM_FUNCTIONS, classes: ZOOM_CLASSES };\n",
    );
    out.push_str("\nfn zoom_globals(env: &Env) -> Vec<Option<Value>> {\n    vec![");
    let reads: Vec<String> = env_fields
        .iter()
        .map(|field| match field.cell {
            true => format!("env.{}.as_ref().map(cell_get)", field.name),
            false => format!("env.{}.clone()", field.name),
        })
        .collect();
    out.push_str(&reads.join(", "));
    out.push_str("]\n}\n");
    out
}

/// The user's name for an `Env` field: `v_total` or `g2_LIMIT` reads `total` or
/// `LIMIT`.
fn class_methods<'p>(program: &'p Program, file_id: u32, class: &str) -> Vec<FuncDefRef<'p>> {
    program
        .files
        .iter()
        .filter(|file| file.file_id == file_id)
        .flat_map(|file| &file.script.stmts)
        .filter_map(|stmt| match stmt {
            Stmt::ObjDef { name, methods, .. } if name == class => Some(methods),
            _ => None,
        })
        .flat_map(|methods| methods.iter().filter_map(FuncDefRef::of))
        .collect()
}
