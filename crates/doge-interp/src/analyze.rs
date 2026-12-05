//! Builds the callable and class tables incrementally: a REPL snippet appends new
//! ids without renumbering old ones, so function values created by earlier
//! snippets keep working.

use std::collections::HashMap;
use std::rc::Rc;

use doge_compiler as dc;
use doge_runtime::{DogeResult, Value};

use crate::{by_id_mut, cell, Callable, Cell, ClassData, Ctx, Interp, Locals, Template};

impl Interp {
    /// Returns the file's top-level functions, each with its `fn_id`, for
    /// [`Interp::hoist_functions`]. A `module` names its lambdas by its path.
    pub(crate) fn analyze_file<'a>(
        &mut self,
        stmts: &'a [dc::Stmt],
        fid: u32,
        module: Option<&str>,
    ) -> Vec<(dc::FuncDefRef<'a>, usize)> {
        let mut top_level = Vec::new();
        for def in stmts.iter().filter_map(dc::FuncDefRef::of) {
            let id = self.analyze_fn(def, fid, None);
            self.scope_of_mut(fid)
                .funcs
                .insert(def.name.to_string(), id);
            top_level.push((def, id));
        }

        // Class ids first: a parent may be declared later in the file.
        let mut new_classes: Vec<(u32, Option<&dc::Parent>, &[dc::Stmt])> = Vec::new();
        for stmt in stmts {
            if let dc::Stmt::ObjDef {
                name,
                parent,
                methods,
                consts,
                ..
            } = stmt
            {
                let class_id = self.classes.len() as u32;
                self.classes.push(Rc::new(ClassData {
                    name: name.clone(),
                    parent: None,
                    methods: HashMap::new(),
                    fid,
                    consts: dc::const_names(consts).map(str::to_string).collect(),
                    ctor_fn_id: 0,
                }));
                self.scope_of_mut(fid)
                    .class_ids
                    .insert(name.clone(), class_id);
                new_classes.push((class_id, parent.as_ref(), methods));
            }
        }
        // What `super` resolves against in each lambda written in a method.
        let mut lambda_supers: HashMap<u32, u32> = HashMap::new();
        for (class_id, parent, methods) in new_classes {
            let parent_id = parent.and_then(|p| self.parent_class(fid, p));
            let class_name = self.class(class_id).name.clone();
            let mut method_templates = HashMap::new();
            for def in methods.iter().filter_map(dc::FuncDefRef::of) {
                let label = format!("{class_name}.{}", def.name);
                let template = self.template(def, fid, (parent_id, &label));
                method_templates.insert(def.name.to_string(), Rc::new(template));
                if let Some(parent_id) = parent_id {
                    for lambda in dc::lambdas(def.body) {
                        lambda_supers.insert(lambda.span.start, parent_id);
                    }
                }
            }
            let ctor_fn_id = self.add_callable(Callable::Ctor(class_id));
            let consts = self.class(class_id).consts.clone();
            *by_id_mut(&mut self.classes, class_id as usize) = Rc::new(ClassData {
                name: class_name,
                parent: parent_id,
                methods: method_templates,
                fid,
                consts,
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
                    let id = self.analyze_fn(def, fid, None);
                    self.scope_of_mut(fid)
                        .block_funcs
                        .insert(def.name.to_string(), id);
                }
            }
        }

        for lambda in dc::lambdas(stmts) {
            let template = Template {
                file_id: fid,
                label: Rc::from(lambda.label(module)),
                params: lambda.params.clone(),
                body: Rc::from(lambda.body_stmts()),
                frame: lambda.frame.clone(),
                nested: HashMap::new(),
                super_class: lambda_supers.get(&lambda.span.start).copied(),
            };
            let label = template.label.clone();
            let id = self.add_callable(Callable::User(template));
            self.lambdas.insert((fid, lambda.span.start), (id, label));
        }
        top_level
    }

    /// `super_class` is what `super` in it resolves against: the parent of the
    /// class whose method it is written in.
    fn analyze_fn(&mut self, def: dc::FuncDefRef, fid: u32, super_class: Option<u32>) -> usize {
        let template = self.template(def, fid, (super_class, def.name));
        self.add_callable(Callable::User(template))
    }

    /// `label` names the function in a stack frame, as codegen names it; a
    /// function it nests shares its `super_class`.
    fn template(
        &mut self,
        def: dc::FuncDefRef,
        fid: u32,
        (super_class, label): (Option<u32>, &str),
    ) -> Template {
        let nested = dc::child_funcdefs(def.body)
            .into_iter()
            .map(|child| {
                let id = self.analyze_fn(child, fid, super_class);
                (child.name.to_string(), id)
            })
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
    pub(crate) fn hoist_functions(&mut self, top_level: &[(dc::FuncDefRef, usize)], fid: u32) {
        let top = Locals::default();
        for &(def, id) in top_level {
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
        #[expect(
            clippy::expect_used,
            reason = "analysis gives each function a block or a body defines an id up front"
        )]
        let id = *defined.get(name).expect(
            "compiler bug: analysis registers every nested function before its definition runs",
        );
        let binds = match self.callable(id).as_ref() {
            Callable::User(template) => template.frame.binds,
            _ => dc::Res::Unresolved,
        };
        Ok((self.function_value(id, name, cx)?, binds))
    }

    /// A function value carrying the cells its closure captures from `cx`.
    pub(crate) fn function_value(&mut self, id: usize, name: &str, cx: Ctx) -> DogeResult<Value> {
        let callable = self.callable(id).clone();
        let captures = match callable.as_ref() {
            Callable::User(template) => self.captured(&template.frame, cx)?,
            _ => Vec::new(),
        };
        Ok(Value::function(id as u32, name, captures))
    }

    /// The cells a frame laid out as `layout` captures from `cx`: an enclosing
    /// frame's, or a top-level loop's global cells.
    pub(crate) fn captured(&mut self, layout: &dc::FrameLayout, cx: Ctx) -> DogeResult<Vec<Cell>> {
        let mut captures = Vec::with_capacity(layout.cells as usize);
        for (captured, at) in &layout.captures {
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
        Ok(captures)
    }
}
