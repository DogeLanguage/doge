use std::rc::Rc;

use doge_compiler as dc;
use doge_runtime::{
    builtin_method, callee_function, enter_call, exit_call, object_class_id, DogeError, DogeResult,
    ErrorKind, Value,
};

use crate::{cell, Callable, Ctx, Flow, Interp, Locals, ModuleRef, NativeTarget, Template};

type EvaluatedArgs = (Vec<Value>, Vec<(String, Value)>);

/// A call reached through its callee and arguments: the outer error is a
/// failure evaluating them, already located where it happened; the inner result
/// is the call's own outcome, which [`Interp::eval_call`] locates at the call.
type Called = DogeResult<DogeResult<Value>>;

impl Interp {
    /// Resolves the callee the same way the compiler does: a known
    /// function/constructor/module member statically, anything else through its value.
    /// A failing call is located at the call expression's `span`, once its
    /// arguments are evaluated.
    pub(crate) fn eval_call(
        &mut self,
        callee: &dc::Expr,
        (args, kwargs): (&[dc::Expr], &[(String, dc::Expr)]),
        span: dc::Span,
        cx: Ctx,
    ) -> DogeResult<Value> {
        let called = match callee {
            dc::Expr::Ident { name, res, .. } => {
                self.call_name((name, *res), (args, kwargs), cx)?
            }
            dc::Expr::Attr { obj, name, .. } => match self.module_base(obj, cx) {
                Some((module, base)) => {
                    return self.call_module_member(module, (base, name), (args, kwargs), span, cx)
                }
                None => self.call_attr(obj, name, (args, kwargs), cx)?,
            },
            other => {
                let value = self.eval(other, cx)?;
                self.call_with(value, (args, kwargs), cx)?
            }
        };
        self.at(called, cx, span)
    }

    fn call_name(
        &mut self,
        (name, res): (&str, dc::Res),
        (args, kwargs): (&[dc::Expr], &[(String, dc::Expr)]),
        cx: Ctx,
    ) -> Called {
        if res.is_variable() {
            let value = match self.read_name(cx, name, res) {
                Ok(value) => value,
                Err(err) => return Ok(Err(err)),
            };
            return self.call_with(value, (args, kwargs), cx);
        }
        match self.slot_value(cx, res) {
            Some(value) => self.call_with(value, (args, kwargs), cx),
            None => self.call_static((name, res), (args, kwargs), cx),
        }
    }

    /// A builtin or a class called by name.
    #[inline(never)]
    fn call_static(
        &mut self,
        (name, res): (&str, dc::Res),
        (args, kwargs): (&[dc::Expr], &[(String, dc::Expr)]),
        cx: Ctx,
    ) -> Called {
        let builtin = match res {
            dc::Res::Builtin(at) => self.builtin_ids.get(at as usize).copied(),
            _ => None,
        };
        let class = match res {
            dc::Res::Class => self.class_id_in(cx.fid, name),
            _ => None,
        };
        if let (Some(id), dc::Res::Builtin(at)) = (builtin, res) {
            let args = self.eval_builtin_args(at, (args, kwargs), cx)?;
            Ok(self.call_id(id, &[], args, Vec::new(), name))
        } else if let Some(class_id) = class {
            let (args, kwargs) = self.eval_args(args, kwargs, cx)?;
            Ok(self.construct(class_id, args, kwargs, name))
        } else {
            Ok(Err(DogeError::type_error(format!(
                "cannot call {name}: it is not a function"
            ))))
        }
    }

    fn call_attr(
        &mut self,
        obj: &dc::Expr,
        name: &str,
        (args, kwargs): (&[dc::Expr], &[(String, dc::Expr)]),
        cx: Ctx,
    ) -> Called {
        let recv = self.eval(obj, cx)?;
        let args = self.eval_positional(args, kwargs, cx)?;
        Ok(self.call_method(recv, name, args))
    }

    /// Calls `value` with the arguments evaluated in order.
    fn call_with(
        &mut self,
        value: Value,
        (args, kwargs): (&[dc::Expr], &[(String, dc::Expr)]),
        cx: Ctx,
    ) -> Called {
        let (args, kwargs) = self.eval_args(args, kwargs, cx)?;
        Ok(self.call_value(value, args, kwargs))
    }

    /// Call a top-level function of the entry file by name with no arguments. The
    /// test runner drives each `test`-prefixed function through this, after
    /// [`Interp::run`](crate::Interp::run) has run the file's top-level code.
    pub fn call_entry_function(&mut self, name: &str) -> DogeResult<Value> {
        let value = self.global(0, name).ok_or_else(|| {
            DogeError::new(ErrorKind::ValueError, format!("no function named {name}"))
        })?;
        self.call_value(value, Vec::new(), Vec::new())
    }

    /// A builtin's arguments in parameter order, evaluated in written order:
    /// an omitted parameter before a given one reads as `none`, and omitted
    /// trailing ones are left off, as the compiled call passes them.
    fn eval_builtin_args(
        &mut self,
        at: u32,
        (args, kwargs): (&[dc::Expr], &[(String, dc::Expr)]),
        cx: Ctx,
    ) -> DogeResult<Vec<Value>> {
        if kwargs.is_empty() {
            return self.eval_positional(args, kwargs, cx);
        }
        let builtin = dc::BUILTINS
            .get(at as usize)
            .expect("compiler bug: a resolved builtin is in the compiler's table");
        let names: Vec<&str> = kwargs.iter().map(|(name, _)| name.as_str()).collect();
        let slots = builtin.bind(args.len(), &names).map_err(|err| {
            DogeError::type_error(err.describe(builtin.name, || builtin.arity_phrase()))
        })?;
        let mut written = Vec::with_capacity(args.len() + kwargs.len());
        for arg in args.iter().chain(kwargs.iter().map(|(_, value)| value)) {
            written.push(self.eval(arg, cx)?);
        }
        let given = slots
            .iter()
            .rposition(Option::is_some)
            .map_or(0, |last| last + 1);
        Ok(slots[..given]
            .iter()
            .map(|slot| slot.map_or(Value::None, |i| written[i].clone()))
            .collect())
    }

    fn eval_positional(
        &mut self,
        args: &[dc::Expr],
        kwargs: &[(String, dc::Expr)],
        cx: Ctx,
    ) -> DogeResult<Vec<Value>> {
        positional_only(kwargs)?;
        let mut out = Vec::with_capacity(args.len());
        for arg in args {
            match arg {
                dc::Expr::Spread { expr, span } => {
                    let value = self.eval(expr, cx)?;
                    self.at(doge_runtime::spread_into(&mut out, value), cx, *span)?;
                }
                _ => out.push(self.eval(arg, cx)?),
            }
        }
        Ok(out)
    }

    fn eval_args(
        &mut self,
        args: &[dc::Expr],
        kwargs: &[(String, dc::Expr)],
        cx: Ctx,
    ) -> DogeResult<EvaluatedArgs> {
        let positional = self.eval_positional(args, &[], cx)?;
        let mut keyword = Vec::with_capacity(kwargs.len());
        for (name, value) in kwargs {
            keyword.push((name.clone(), self.eval(value, cx)?));
        }
        Ok((positional, keyword))
    }

    /// Arity diagnostics name the function by its own definition name, not the
    /// call site.
    pub(crate) fn call_value(
        &mut self,
        value: Value,
        args: Vec<Value>,
        kwargs: Vec<(String, Value)>,
    ) -> DogeResult<Value> {
        if let Value::BoundMethod(m) = &value {
            positional_only(&kwargs)?;
            let recv = m.receiver.clone();
            let method = m.method.clone();
            return self.call_method(recv, &method, args);
        }
        let func = callee_function(&value)?;
        self.call_id(
            func.fn_id as usize,
            &func.captures,
            args,
            kwargs,
            &func.name,
        )
    }

    fn call_id(
        &mut self,
        id: usize,
        captures: &[crate::Cell],
        args: Vec<Value>,
        kwargs: Vec<(String, Value)>,
        label: &str,
    ) -> DogeResult<Value> {
        let callable = self.callables[id].clone();
        match callable.as_ref() {
            Callable::Native(native) => {
                let (min, max) = native.arity;
                match native.target {
                    NativeTarget::Runtime(wrapper) => {
                        doge_runtime::call_native(&native.name, min, max, &args, wrapper)
                    }
                    NativeTarget::Engine(wrapper) => {
                        doge_runtime::call_native(&native.name, min, max, &args, |args| {
                            wrapper(args, self)
                        })
                    }
                    NativeTarget::PackZoom => {
                        doge_runtime::call_native(&native.name, min, max, &args, |args| {
                            self.interp_zoom(args)
                        })
                    }
                }
            }
            Callable::User(template) => {
                self.call_user(template, (captures, Some(id)), args, kwargs, None, label)
            }
            Callable::Ctor(class_id) => self.construct(*class_id, args, kwargs, label),
        }
    }

    /// Binding comes before the recursion guard because the compiled program binds
    /// at the call site or in the dispatcher, before the callee counts against the
    /// limit.
    fn call_user(
        &mut self,
        template: &Template,
        callee: Callee,
        args: Vec<Value>,
        kwargs: Vec<(String, Value)>,
        self_value: Option<Value>,
        label: &str,
    ) -> DogeResult<Value> {
        doge_runtime::check_interrupt()?;
        let bound = self.bind_args(&template.params, args, kwargs, label)?;
        enter_call(&mut self.depth)?;
        let result = self.user_body(template, callee, bound, self_value);
        exit_call(&mut self.depth);
        result
    }

    fn user_body(
        &mut self,
        template: &Template,
        callee: Callee,
        bound: Vec<Value>,
        self_value: Option<Value>,
    ) -> DogeResult<Value> {
        let frame = self.call_frame(template, callee, bound, self_value);
        let cx = Ctx {
            frame: &frame,
            fid: template.file_id,
            func: Some(template),
        };
        match self.exec_stmts(&template.body, cx)? {
            Flow::Return(value) => Ok(value),
            // Falls off the end; a stray `bork`/`continue` is checked away.
            _ => Ok(Value::None),
        }
    }

    /// A call's frame: its captured cells, then a fresh cell for each of its own
    /// that a nested function captures, every slot `none` until `self` and the
    /// parameters fill theirs, and a closure's own name the running function.
    #[inline(never)]
    fn call_frame(
        &self,
        template: &Template,
        (captures, id): Callee,
        bound: Vec<Value>,
        self_value: Option<Value>,
    ) -> Locals {
        let layout = &template.frame;
        let mut cells = Vec::with_capacity(layout.cells as usize);
        cells.extend(captures.iter().cloned());
        cells.resize_with(layout.cells as usize, || cell(Value::None));
        let mut values = vec![Value::None; layout.values as usize];
        let itself = id
            .filter(|_| layout.itself != dc::Res::Unresolved)
            .map(|id| Value::function(id as u32, &template.label, captures.to_vec()));
        let slots = layout
            .params
            .iter()
            .chain(itself.is_some().then_some(&layout.itself));
        for (slot, value) in slots.zip(self_value.into_iter().chain(bound).chain(itself)) {
            match slot {
                dc::Res::Local(at) => {
                    if let Some(place) = values.get_mut(*at as usize) {
                        *place = value;
                    }
                }
                dc::Res::Cell(at) => {
                    if let Some(place) = cells.get_mut(*at as usize) {
                        *place = cell(value);
                    }
                }
                _ => {}
            }
        }
        Locals {
            values: std::cell::RefCell::new(values),
            cells: std::cell::RefCell::new(cells),
        }
    }

    /// Binds as [`dc::Params::bind_plan`] plans it, one value per binding slot. A
    /// default is evaluated only for a slot no argument reached.
    pub(crate) fn bind_args(
        &mut self,
        params: &dc::Params,
        args: Vec<Value>,
        kwargs: Vec<(String, Value)>,
        label: &str,
    ) -> DogeResult<Vec<Value>> {
        let names: Vec<&str> = kwargs.iter().map(|(name, _)| name.as_str()).collect();
        let plan = params
            .bind_plan(args.len(), &names)
            .map_err(|err| DogeError::type_error(err.message(label, params)))?;
        let mut bound = Vec::with_capacity(plan.slots.len() + 1);
        for slot in plan.slots {
            bound.push(match slot {
                dc::Slot::Arg(i) => args[i].clone(),
                dc::Slot::Kw(j) => kwargs[j].1.clone(),
                dc::Slot::Default(default) => self.eval_default(default)?,
            });
        }
        if let Some(rest) = plan.rest {
            bound.push(Value::list(args[rest].to_vec()));
        }
        Ok(bound)
    }

    /// A default is a literal: it reads no names, and a failure is located at the
    /// call that needed it.
    fn eval_default(&mut self, default: &dc::Expr) -> DogeResult<Value> {
        let sited = std::mem::replace(&mut self.unsited, true);
        let value = self.eval(default, Ctx::top(&Locals::default(), 0));
        self.unsited = sited;
        value
    }

    fn call_method(&mut self, recv: Value, name: &str, args: Vec<Value>) -> DogeResult<Value> {
        if !matches!(recv, Value::Object(_)) {
            return builtin_method(&recv, name, args, &mut |f, a| {
                self.call_value(f, a, Vec::new())
            });
        }
        let class_id = object_class_id(&recv)?;
        match self.resolve_method(class_id, name) {
            Some((template, _)) => {
                let label = template.label.clone();
                self.call_user(&template, (&[], None), args, Vec::new(), Some(recv), &label)
            }
            None => Err(doge_runtime::no_such_method(&recv, name)),
        }
    }

    #[inline(never)]
    pub(crate) fn eval_super_call(
        &mut self,
        method: &str,
        args: &[dc::Expr],
        span: dc::Span,
        cx: Ctx,
    ) -> DogeResult<Value> {
        let (template, self_value) = self.super_target(method, cx).expect(
            "compiler bug: the checker allows super only in a method whose parent class defines it",
        );
        let args = self.eval_positional(args, &[], cx)?;
        let label = template.label.clone();
        let called = self.call_user(
            &template,
            (&[], None),
            args,
            Vec::new(),
            Some(self_value),
            &label,
        );
        self.at(called, cx, span)
    }

    /// The method and the receiver.
    fn super_target(&self, method: &str, cx: Ctx) -> Option<(Rc<Template>, Value)> {
        let func = cx.func?;
        let (template, _) = self.resolve_method(func.super_class?, method)?;
        let self_value = self.slot_value(cx, *func.frame.params.first()?)?;
        Some((template, self_value))
    }

    /// The nearest definition up the ancestry, with the class that defines it.
    pub(crate) fn resolve_method(&self, class_id: u32, name: &str) -> Option<(Rc<Template>, u32)> {
        let parent_of = |cid: u32| self.classes[cid as usize].parent;
        dc::walk_ancestry(class_id, parent_of, self.classes.len())
            .find_map(|cid| Some((self.classes[cid as usize].methods.get(name)?.clone(), cid)))
    }

    #[inline(never)]
    fn construct(
        &mut self,
        class_id: u32,
        args: Vec<Value>,
        kwargs: Vec<(String, Value)>,
        label: &str,
    ) -> DogeResult<Value> {
        let class = self.classes[class_id as usize].clone();
        let object = Value::object(class_id, &class.name);
        match self.resolve_method(class_id, "init") {
            Some((init, _)) => {
                self.call_user(
                    &init,
                    (&[], None),
                    args,
                    kwargs,
                    Some(object.clone()),
                    label,
                )?;
            }
            None => {
                // No `init` anywhere in the chain: construction takes no arguments.
                self.bind_args(&dc::Params::default(), args, kwargs, label)?;
            }
        }
        Ok(object)
    }

    /// `base.member(args)` on a module, located at the call's `span` once its
    /// arguments are evaluated.
    #[inline(never)]
    fn call_module_member(
        &mut self,
        module: ModuleRef,
        (base, member): (&str, &str),
        (args, kwargs): (&[dc::Expr], &[(String, dc::Expr)]),
        span: dc::Span,
        cx: Ctx,
    ) -> DogeResult<Value> {
        let no_member = || DogeError::attr_error(format!("{base} has no member {member}"));
        let called = match module {
            ModuleRef::Stdlib(m) => {
                let args = self.eval_positional(args, kwargs, cx)?;
                match self
                    .module_fn_ids
                    .get(&(m.name.to_string(), member.to_string()))
                {
                    Some(id) => self.call_id(*id, &[], args, Vec::new(), member),
                    None => Err(no_member()),
                }
            }
            ModuleRef::User(mfid) => {
                let (args, kwargs) = self.eval_args(args, kwargs, cx)?;
                if let Some(class_id) = self.class_id_in(mfid, member) {
                    let label = format!("{base}.{member}");
                    self.construct(class_id, args, kwargs, &label)
                } else {
                    match self.global(mfid, member) {
                        Some(value) => self.call_value(value, args, kwargs),
                        None => Err(no_member()),
                    }
                }
            }
        };
        self.at(called, cx, span)
    }
}

/// The checker reports the same message, so this fires only for an unchecked
/// program.
fn positional_only<T>(kwargs: &[T]) -> DogeResult<()> {
    if kwargs.is_empty() {
        return Ok(());
    }
    Err(DogeError::type_error(dc::KEYWORD_DYNAMIC_MESSAGE))
}

/// What a call runs with besides its arguments: the cells a closure captured,
/// and its `fn_id` for a body that names the function itself.
type Callee<'a> = (&'a [crate::Cell], Option<usize>);
