//! Mirrors the compiled `pack.zoom` trampoline: the callee, its arguments, and
//! the globals its code can reach are deep-copied to the pup's thread, and the
//! result (or error) is packed back. The pup rebuilds the session by replaying
//! its units, so no module initializer runs twice, in a script or the REPL.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use doge_compiler as dc;
use doge_runtime::{
    finish_pup, pack_value, snapshot_globals, spawn_pup, unpack_packed, DogeError, DogeResult,
    PackMode, Packed, PackedError, Reach, Value, ZoomTable,
};

use crate::{cell, Callable, Interp, ModuleRef, Template, Unit};

const NONE: &Value = &Value::None;

/// The copied globals: each one's home file, name, and copy.
type Copied = Vec<(u32, String, Packed)>;

impl Interp {
    /// The argument count is already checked against the `MODULES` table.
    pub(crate) fn interp_zoom(&mut self, args: &[Value]) -> DogeResult<Value> {
        let callee = args.first().unwrap_or(NONE);
        let job = args.get(1).unwrap_or(NONE);
        if !matches!(
            callee,
            Value::Function(_) | Value::Class(_) | Value::BoundMethod(_)
        ) {
            return Err(DogeError::type_error(format!(
                "pack.zoom needs something callable to run, got {}",
                callee.describe()
            )));
        }
        let items = match job {
            Value::List(items) => items.borrow().clone(),
            _ => {
                return Err(DogeError::type_error(format!(
                    "pack.zoom needs a List of arguments, got {}",
                    job.describe()
                )))
            }
        };
        let globals = self.reachable_globals(&[callee, job])?;
        let packed_callee = pack_value(callee, PackMode::Snapshot)?;
        let mut packed_args = Vec::with_capacity(items.len());
        for item in &items {
            packed_args.push(pack_value(item, PackMode::Transfer)?);
        }
        let units = self.units.clone();

        spawn_pup(move || run_pup(units, globals, packed_callee, packed_args))
    }

    /// Each file that owns a top level, in file order: the same on both sides of a
    /// zoom, since the pup replays the same units.
    fn homes(&self) -> Vec<u32> {
        (0..self.next_fid())
            .filter(|&fid| self.home_of[fid as usize] == fid)
            .collect()
    }

    /// The globals `roots` can reach (see `doge_runtime::snapshot_globals`), from
    /// what each function and class of the session names.
    fn reachable_globals(&self, roots: &[&Value]) -> DogeResult<Copied> {
        let mut slots: Vec<(u32, String, Value)> = Vec::new();
        for home in self.homes() {
            let mut names: Vec<(String, Value)> = self
                .globals(home)
                .borrow()
                .iter()
                .map(|(name, value)| (name.clone(), value.borrow().clone()))
                .collect();
            names.sort_by(|a, b| a.0.cmp(&b.0));
            slots.extend(names.into_iter().map(|(name, value)| (home, name, value)));
        }
        let index: HashMap<(u32, &str), u32> = slots
            .iter()
            .enumerate()
            .map(|(at, (home, name, _))| ((*home, name.as_str()), at as u32))
            .collect();
        let resolver = Resolver {
            interp: self,
            index: &index,
        };
        let functions: Vec<Lists> = self
            .callables
            .iter()
            .map(|callable| {
                match &**callable {
                    Callable::User(template) => resolver.template(template, false),
                    Callable::Ctor(class_id) => Names {
                        classes: BTreeSet::from([*class_id]),
                        ..Names::default()
                    },
                    Callable::Native(_) => Names::default(),
                }
                .lists()
            })
            .collect();
        let classes: Vec<Lists> = self
            .classes
            .iter()
            .map(|class| {
                let mut names = Names::default();
                names.classes.extend(class.parent);
                for template in class.methods.values() {
                    names.merge(resolver.template(template, true));
                }
                names.lists()
            })
            .collect();
        let functions: Vec<Reach> = functions.iter().map(Lists::reach).collect();
        let classes: Vec<Reach> = classes.iter().map(Lists::reach).collect();
        let shown: Vec<&str> = slots.iter().map(|(_, name, _)| name.as_str()).collect();
        let values: Vec<Value> = slots.iter().map(|(_, _, value)| value.clone()).collect();
        let table = ZoomTable {
            names: &shown,
            functions: &functions,
            classes: &classes,
        };
        let copied = snapshot_globals(&table, &values, roots)?;
        Ok(slots
            .into_iter()
            .zip(copied)
            .filter_map(|((home, name, _), packed)| Some((home, name, packed?)))
            .collect())
    }

    /// Only the copied globals are set; the rest keep what replaying left them.
    fn restore_globals(&mut self, globals: Copied) {
        for (home, name, packed) in globals {
            let value = unpack_packed(packed);
            let scope = self.globals(home);
            let mut scope = scope.borrow_mut();
            match scope.get(&name) {
                Some(existing) => *existing.borrow_mut() = value,
                None => {
                    scope.insert(name, cell(value));
                }
            }
        }
    }
}

/// What one function's or class's code names, as `Reach` fields.
#[derive(Default)]
struct Names {
    globals: BTreeSet<u32>,
    functions: BTreeSet<u32>,
    classes: BTreeSet<u32>,
    receives: bool,
}

/// [`Names`] as the sorted lists a `Reach` borrows.
struct Lists {
    globals: Vec<u32>,
    functions: Vec<u32>,
    classes: Vec<u32>,
    receives: bool,
}

impl Names {
    fn merge(&mut self, other: Names) {
        self.globals.extend(other.globals);
        self.functions.extend(other.functions);
        self.classes.extend(other.classes);
        self.receives |= other.receives;
    }

    fn lists(self) -> Lists {
        Lists {
            globals: self.globals.into_iter().collect(),
            functions: self.functions.into_iter().collect(),
            classes: self.classes.into_iter().collect(),
            receives: self.receives,
        }
    }
}

impl Lists {
    fn reach(&self) -> Reach<'_> {
        Reach {
            globals: &self.globals,
            functions: &self.functions,
            classes: &self.classes,
            receives: self.receives,
        }
    }
}

/// Resolves a name free in a function body against its home file's top level.
struct Resolver<'a> {
    interp: &'a Interp,
    index: &'a HashMap<(u32, &'a str), u32>,
}

impl Resolver<'_> {
    fn template(&self, template: &Template, is_method: bool) -> Names {
        let mut params = template.params.binding_names();
        if is_method {
            params.push("self".to_string());
        }
        let home = self.interp.home_of[template.file_id as usize];
        let mut names = Names::default();
        for name in dc::free_names(&params, &template.body) {
            self.name(home, &name, &mut names);
        }
        names
    }

    fn name(&self, home: u32, name: &str, out: &mut Names) {
        let scope = &self.interp.scopes[home as usize];
        if let Some(&at) = self.index.get(&(home, name)) {
            out.globals.insert(at);
        } else if let Some(&id) = scope
            .funcs
            .get(name)
            .or_else(|| scope.block_funcs.get(name))
        {
            out.functions.insert(id as u32);
        } else if let Some(&id) = scope.class_ids.get(name) {
            out.classes.insert(id);
        } else {
            match scope.imports.get(name) {
                Some(ModuleRef::User(module)) => self.module(*module, out),
                Some(ModuleRef::Stdlib(module)) => out.receives |= module.name == "pack",
                None => {}
            }
        }
    }

    /// A module named in code reaches all of it.
    fn module(&self, module: u32, out: &mut Names) {
        let home = self.interp.home_of[module as usize];
        let scope = &self.interp.scopes[home as usize];
        out.globals.extend(
            self.index
                .iter()
                .filter(|((file, _), _)| *file == home)
                .map(|(_, &at)| at),
        );
        out.functions
            .extend(scope.funcs.values().map(|&id| id as u32));
        out.classes.extend(scope.class_ids.values().copied());
    }
}

fn run_pup(
    units: Vec<Arc<Unit>>,
    globals: Copied,
    callee: Packed,
    args: Vec<Packed>,
) -> Result<Packed, PackedError> {
    let mut interp = Interp::new();
    for unit in &units {
        interp.replay(unit);
    }
    interp.units = units;
    interp.restore_globals(globals);

    let callee = unpack_packed(callee);
    let args: Vec<Value> = args.into_iter().map(unpack_packed).collect();
    finish_pup(interp.call_value(callee, args, Vec::new()))
}
