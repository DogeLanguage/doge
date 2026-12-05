//! Builds the callable and class tables incrementally: a REPL snippet appends new
//! ids without renumbering old ones, so function values created by earlier
//! snippets keep working.

use std::collections::HashMap;
use std::rc::Rc;

use doge_compiler as dc;
use doge_runtime::{DogeResult, Value};

use crate::{cell, Callable, ClassData, Ctx, Interp, Locals, Template};

#[derive(Clone, Copy)]
enum Owner {
    Function,
    Method { parent: Option<u32> },
}

impl Interp {
    pub(crate) fn analyze_file(&mut self, stmts: &[dc::Stmt], fid: u32) {
        for def in stmts.iter().filter_map(dc::FuncDefRef::of) {
            let id = self.analyze_fn(def, fid);
            self.scope_of_mut(fid)
                .funcs
                .insert(def.name.to_string(), id);
        }

        // Class ids first: a parent may be declared later in the file.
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
                    parent: None,
                    methods: HashMap::new(),
                    ctor_fn_id: 0,
                }));
                self.scope_of_mut(fid)
                    .class_ids
                    .insert(name.clone(), class_id);
                new_classes.push((class_id, parent.clone(), methods));
            }
        }
        for (class_id, parent, methods) in new_classes {
            let parent_id = parent.and_then(|p| self.class_named(fid, &p));
            let owner = Owner::Method { parent: parent_id };
            let class_name = self.classes[class_id as usize].name.clone();
            let mut method_templates = HashMap::new();
            for def in methods.iter().filter_map(dc::FuncDefRef::of) {
                let label = format!("{class_name}.{}", def.name);
                let template = self.template(def, fid, (owner, &label));
                method_templates.insert(def.name.to_string(), Rc::new(template));
            }
            let ctor_fn_id = self.callables.len();
            self.callables.push(Rc::new(Callable::Ctor(class_id)));
            self.classes[class_id as usize] = Rc::new(ClassData {
                name: self.classes[class_id as usize].name.clone(),
                parent: parent_id,
                methods: method_templates,
                ctor_fn_id,
            });
        }

        for stmt in stmts {
            if matches!(
                stmt,
                dc::Stmt::If { .. }
                    | dc::Stmt::For { .. }
                    | dc::Stmt::While { .. }
                    | dc::Stmt::Try { .. }
            ) {
                for def in dc::child_funcdefs(std::slice::from_ref(stmt)) {
                    let id = self.analyze_fn(def, fid);
                    self.scope_of_mut(fid)
                        .block_funcs
                        .insert(def.name.to_string(), id);
                }
            }
        }
    }

    fn analyze_fn(&mut self, def: dc::FuncDefRef, fid: u32) -> usize {
        let template = self.template(def, fid, (Owner::Function, def.name));
        self.callables.push(Rc::new(Callable::User(template)));
        self.callables.len() - 1
    }

    /// `label` names the function in a stack frame, as codegen names it.
    fn template(
        &mut self,
        def: dc::FuncDefRef,
        fid: u32,
        (owner, label): (Owner, &str),
    ) -> Template {
        let super_class = match owner {
            Owner::Function => None,
            Owner::Method { parent } => parent,
        };
        let nested = dc::child_funcdefs(def.body)
            .into_iter()
            .map(|child| (child.name.to_string(), self.analyze_fn(child, fid)))
            .collect();
        Template {
            file_id: fid,
            label: Rc::from(label),
            params: def.params.clone(),
            body: Rc::from(def.body.to_vec().into_boxed_slice()),
            frame: def.frame.clone(),
            nested,
            super_class,
        }
    }

    /// Functions nested in blocks are bound when their definition statement runs,
    /// not here.
    pub(crate) fn hoist_functions(&mut self, stmts: &[dc::Stmt], fid: u32) {
        let top = Locals::default();
        for def in stmts.iter().filter_map(dc::FuncDefRef::of) {
            let id = *self.scope_of(fid).funcs.get(def.name).expect(
                "compiler bug: analysis registers every top-level function before hoisting",
            );
            let cx = Ctx::top(&top, fid);
            let value = Value::function(id as u32, def.name, Vec::new());
            self.store(cx, def.frame.binds, value);
        }
    }

    /// The value of the function a definition statement makes, and where the
    /// statement binds it.
    pub(crate) fn make_function(&mut self, name: &str, cx: Ctx) -> DogeResult<(Value, dc::Res)> {
        let defined = match cx.func {
            Some(func) => &func.nested,
            None => &self.scope_of(cx.fid).block_funcs,
        };
        let id = *defined.get(name).expect(
            "compiler bug: analysis registers every nested function before its definition runs",
        );
        let binds = match self.callables[id].as_ref() {
            Callable::User(template) => template.frame.binds,
            _ => dc::Res::Unresolved,
        };
        Ok((self.function_value(id, name, cx)?, binds))
    }

    /// A function value carrying the cells its closure captures from `cx`: an
    /// enclosing frame's, or a top-level loop's global cells.
    fn function_value(&mut self, id: usize, name: &str, cx: Ctx) -> DogeResult<Value> {
        let callable = self.callables[id].clone();
        let mut captures = Vec::new();
        if let Callable::User(template) = callable.as_ref() {
            for (captured, at) in &template.frame.captures {
                captures.push(match at {
                    dc::Res::GlobalCell(slot) => self.global_cell(cx, captured, *slot)?,
                    dc::Res::Cell(at) => cx
                        .frame
                        .cells
                        .borrow()
                        .get(*at as usize)
                        .cloned()
                        .unwrap_or_else(|| cell(Value::None)),
                    _ => cell(Value::None),
                });
            }
        }
        Ok(Value::function(id as u32, name, captures))
    }
}
