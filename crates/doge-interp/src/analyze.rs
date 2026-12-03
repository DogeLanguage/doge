//! The static pass that turns a file's statements into the interpreter's
//! callable and class tables. It mirrors the compiler's whole-program analysis:
//! every function and closure gets a program-wide `fn_id` and records the
//! enclosing names it captures (decided by the compiler's `capture_layout`, so
//! both engines capture identically), and every object becomes a `ClassData`
//! holding its method templates, with a program-wide `class_id` and its parent
//! resolved within its file. Runs incrementally: a REPL snippet appends new ids
//! without renumbering old ones, so function values created by earlier snippets
//! keep working.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use doge_compiler as dc;
use doge_runtime::Value;

use crate::{cell, Callable, ClassData, Ctx, Interp, Template};

/// What a template's body belongs to: a plain function, or a method of a class
/// whose parent (if any) `super` resolves against.
#[derive(Clone, Copy)]
enum Owner {
    Function,
    Method { parent: Option<u32> },
}

impl Interp {
    /// Analyze every top-level definition in `stmts` (belonging to file `fid`):
    /// register top-level functions, object classes (with methods), and closures.
    pub(crate) fn analyze_file(&mut self, stmts: &[dc::Stmt], fid: u32) {
        let empty = HashSet::new();

        for def in stmts.iter().filter_map(dc::FuncDefRef::of) {
            let id = self.analyze_fn(def, fid, &empty);
            self.file_funcs[fid as usize].insert(def.name.to_string(), id);
        }

        // Objects: assign class ids first (a parent may be declared later in the
        // file), then resolve parents, then build each method's template.
        let mut new_classes: Vec<(u32, Option<String>, &[dc::Stmt])> = Vec::new();
        for stmt in stmts {
            if let dc::Stmt::ObjDef {
                name,
                parent,
                methods,
                ..
            } = stmt
            {
                let class_id = self.classes.len() as u32;
                self.classes.push(Rc::new(ClassData {
                    name: name.clone(),
                    file_id: fid,
                    parent: None,
                    methods: HashMap::new(),
                    ctor_fn_id: 0,
                }));
                self.file_class_ids[fid as usize].insert(name.clone(), class_id);
                new_classes.push((class_id, parent.clone(), methods));
            }
        }
        for (class_id, parent, methods) in new_classes {
            let parent_id = parent.and_then(|p| self.class_id_in(fid, &p));
            let owner = Owner::Method { parent: parent_id };
            let mut method_templates = HashMap::new();
            for def in methods.iter().filter_map(dc::FuncDefRef::of) {
                let template = self.template(def, fid, owner, &empty);
                method_templates.insert(def.name.to_string(), Rc::new(template));
            }
            // Register the constructor as a callable so a class name used as a
            // value dispatches here to build an instance.
            let ctor_fn_id = self.callables.len();
            self.callables.push(Rc::new(Callable::Ctor(class_id)));
            self.classes[class_id as usize] = Rc::new(ClassData {
                name: self.classes[class_id as usize].name.clone(),
                file_id: fid,
                parent: parent_id,
                methods: method_templates,
                ctor_fn_id,
            });
        }

        // Closures nested inside top-level blocks capture nothing (their enclosing
        // scope is the file's run body, which holds no cells).
        for stmt in stmts {
            if matches!(
                stmt,
                dc::Stmt::If { .. }
                    | dc::Stmt::For { .. }
                    | dc::Stmt::While { .. }
                    | dc::Stmt::Try { .. }
            ) {
                for def in dc::child_funcdefs(std::slice::from_ref(stmt)) {
                    let id = self.analyze_fn(def, fid, &empty);
                    self.file_scopes[fid as usize]
                        .block_funcs
                        .insert(def.name.to_string(), id);
                }
            }
        }
    }

    /// Analyze one function or closure into a callable, returning its `fn_id`.
    fn analyze_fn(
        &mut self,
        def: dc::FuncDefRef,
        fid: u32,
        enclosing_cells: &HashSet<String>,
    ) -> usize {
        let template = self.template(def, fid, Owner::Function, enclosing_cells);
        self.callables.push(Rc::new(Callable::User(template)));
        self.callables.len() - 1
    }

    /// Build the template of one function, method, or closure: its capture names
    /// (the free names that are cells in the enclosing frame) and the `fn_id` of
    /// every function its body defines, analyzed first.
    fn template(
        &mut self,
        def: dc::FuncDefRef,
        fid: u32,
        owner: Owner,
        enclosing_cells: &HashSet<String>,
    ) -> Template {
        let (is_method, super_class) = match owner {
            Owner::Function => (false, None),
            Owner::Method { parent } => (true, parent),
        };
        let layout = dc::capture_layout(def.params, is_method, def.body, enclosing_cells);
        let nested = dc::child_funcdefs(def.body)
            .into_iter()
            .map(|child| {
                let id = self.analyze_fn(child, fid, &layout.cell_names);
                (child.name.to_string(), id)
            })
            .collect();
        Template {
            file_id: fid,
            params: def.params.clone(),
            body: Rc::from(def.body.to_vec().into_boxed_slice()),
            capture_names: layout.captures,
            nested,
            super_class,
        }
    }

    /// Bind every top-level function defined in `stmts` to a function value in the
    /// file scope `cx`. Functions nested in blocks are bound when their definition
    /// statement runs, not here.
    pub(crate) fn hoist_functions(&mut self, stmts: &[dc::Stmt], cx: Ctx) {
        for stmt in stmts {
            if let dc::Stmt::FuncDef { name, .. } = stmt {
                let id = *self.file_funcs[cx.fid as usize].get(name).expect(
                    "compiler bug: analysis registers every top-level function before hoisting",
                );
                let value = self.function_value(id, name, cx);
                cx.frame.borrow_mut().insert(name.clone(), cell(value));
            }
        }
    }

    /// Build the function value for the nested definition of `name` running in
    /// `cx`: the function the running body (or the file's top-level blocks) defines
    /// under that name.
    pub(crate) fn make_function(&self, name: &str, cx: Ctx) -> Value {
        let defined = match cx.func {
            Some(func) => &func.nested,
            None => &self.file_scopes[cx.fid as usize].block_funcs,
        };
        let id = *defined.get(name).expect(
            "compiler bug: analysis registers every nested function before its definition runs",
        );
        self.function_value(id, name, cx)
    }

    /// The value of the function at `id`, carrying the cells its template captures
    /// from `cx` (falling back to file globals for a hoisted name).
    fn function_value(&self, id: usize, name: &str, cx: Ctx) -> Value {
        let captures = match self.callables[id].as_ref() {
            Callable::User(template) => template
                .capture_names
                .iter()
                .map(|name| self.lookup(cx, name).unwrap_or_else(|| cell(Value::None)))
                .collect(),
            _ => Vec::new(),
        };
        Value::function(id as u32, name, captures)
    }
}
