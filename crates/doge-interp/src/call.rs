//! Calls in every form Doge has: direct function calls, calls through a function
//! value, method dispatch, constructors, module-member calls, and `super`. Each
//! resolves its target, evaluates arguments, binds them to the callee's header
//! (defaults, keyword arguments, and the `many` variadic), and runs the body.

use std::rc::Rc;

use doge_compiler as dc;
use doge_runtime::{
    builtin_method, callee_function, enter_call, exit_call, object_class_id, DogeError, DogeResult,
    ErrorKind, Value,
};

use crate::natives::call_native;
use crate::{cell, scope, Callable, Ctx, Flow, Interp, ModuleRef, Template};

/// A call's evaluated arguments: positional values, then `(name, value)` keyword
/// pairs in source order.
type EvaluatedArgs = (Vec<Value>, Vec<(String, Value)>);

impl Interp {
    /// Evaluate a call expression, resolving the callee the same way the compiler
    /// does: a known function/constructor/module member statically, anything else
    /// through the value it evaluates to.
    pub(crate) fn eval_call(
        &mut self,
        callee: &dc::Expr,
        args: &[dc::Expr],
        kwargs: &[(String, dc::Expr)],
        cx: Ctx,
    ) -> DogeResult<Value> {
        match callee {
            dc::Expr::Ident { name, .. } => {
                // A bound name (local, or a top-level function/variable held as a
                // value) is called through its value.
                if let Some(cell) = self.lookup(cx, name) {
                    let value = cell.borrow().clone();
                    let (args, kwargs) = self.eval_args(args, kwargs, cx)?;
                    return self.call_value(value, args, kwargs);
                }
                if let Some(id) = self.builtin_ids.get(name).copied() {
                    let args = self.eval_positional(args, kwargs, cx)?;
                    return self.call_id(id, Vec::new(), args, Vec::new(), name);
                }
                if let Some(class_id) = self.class_id_in(cx.fid, name) {
                    let (args, kwargs) = self.eval_args(args, kwargs, cx)?;
                    return self.construct(class_id, args, kwargs, name);
                }
                Err(DogeError::type_error(format!(
                    "cannot call {name} — it is not a function"
                )))
            }
            dc::Expr::Attr { obj, name, .. } => match self.module_base(obj, cx) {
                // `nerd.sqrt(...)` / `utils.square(...)`: a member call on a module.
                Some((module, base)) => {
                    self.call_module_member(module, base, name, args, kwargs, cx)
                }
                // `kabosu.speak(...)`: a method call, dispatched on the receiver.
                None => {
                    let recv = self.eval(obj, cx)?;
                    let args = self.eval_positional(args, kwargs, cx)?;
                    self.call_method(recv, name, args)
                }
            },
            // Any other callee expression is called through its value.
            other => {
                let value = self.eval(other, cx)?;
                let (args, kwargs) = self.eval_args(args, kwargs, cx)?;
                self.call_value(value, args, kwargs)
            }
        }
    }

    /// Call a top-level function of the entry file by name with no arguments,
    /// returning its value or the (catchable) error it raised. The test runner
    /// drives each discovered `test`-prefixed function through this, after
    /// [`Interp::prepare`](crate::Interp::prepare) has integrated the program.
    pub fn call_entry_function(&mut self, name: &str) -> DogeResult<Value> {
        let value = self
            .global(0, name)
            .map(|cell| cell.borrow().clone())
            .ok_or_else(|| {
                DogeError::new(ErrorKind::ValueError, format!("no function named {name}"))
            })?;
        self.call_value(value, Vec::new(), Vec::new())
    }

    /// Evaluate the arguments of a call that takes positional arguments only.
    fn eval_positional(
        &mut self,
        args: &[dc::Expr],
        kwargs: &[(String, dc::Expr)],
        cx: Ctx,
    ) -> DogeResult<Vec<Value>> {
        positional_only(kwargs)?;
        let mut out = Vec::with_capacity(args.len());
        for arg in args {
            out.push(self.eval(arg, cx)?);
        }
        Ok(out)
    }

    /// Evaluate positional then keyword arguments, left to right.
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

    /// Call a function value: unwrap it, then dispatch on its `fn_id`. Arity
    /// diagnostics name the function by its own definition name, not the call site.
    /// A bound method routes back through method dispatch, exactly as a direct
    /// `a.speak(...)` would.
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
            func.captures.clone(),
            args,
            kwargs,
            &func.name,
        )
    }

    /// Dispatch a call to the callable at `fn_id`: a native, or a user function
    /// with its captured cells.
    fn call_id(
        &mut self,
        id: usize,
        captures: Vec<crate::Cell>,
        args: Vec<Value>,
        kwargs: Vec<(String, Value)>,
        label: &str,
    ) -> DogeResult<Value> {
        let callable = self.callables[id].clone();
        match callable.as_ref() {
            // `pack.zoom` is the one native that needs interpreter state: it spawns
            // a fresh interpreter over the same program on a new thread.
            Callable::Native(native) if native.runtime_fn == dc::PACK_ZOOM_RUNTIME_FN => {
                let (min, max) = native.arity;
                doge_runtime::call_native(&native.name, min, max, &args, |args| {
                    self.interp_zoom(args)
                })
            }
            Callable::Native(native) => call_native(native, args),
            Callable::User(template) => {
                self.call_user(template, &captures, args, kwargs, None, label)
            }
            // A class value called: build an instance through its constructor.
            Callable::Ctor(class_id) => self.construct(*class_id, args, kwargs, label),
        }
    }

    /// Run a user function/method/closure: bind its arguments, then guard
    /// recursion, build its frame (captures, `self`, parameters, hoisted locals),
    /// execute, and return the value it `return`s (or `none` if it falls off the
    /// end). Binding comes first because the compiled program binds at the call
    /// site or in the dispatcher, before the callee counts against the limit.
    fn call_user(
        &mut self,
        template: &Template,
        captures: &[crate::Cell],
        args: Vec<Value>,
        kwargs: Vec<(String, Value)>,
        self_value: Option<Value>,
        label: &str,
    ) -> DogeResult<Value> {
        let bound = self.bind_args(&template.params, args, kwargs, label, template.file_id)?;
        enter_call(&mut self.depth)?;
        let result = self.user_body(template, captures, bound, self_value);
        exit_call(&mut self.depth);
        result
    }

    fn user_body(
        &mut self,
        template: &Template,
        captures: &[crate::Cell],
        bound: Vec<Value>,
        self_value: Option<Value>,
    ) -> DogeResult<Value> {
        let frame = scope();
        {
            let mut f = frame.borrow_mut();
            for (name, captured) in template.capture_names.iter().zip(captures) {
                f.insert(name.clone(), captured.clone());
            }
            if let Some(self_value) = self_value {
                f.insert("self".to_string(), cell(self_value));
            }
            for (name, value) in template.params.binding_names().iter().zip(bound) {
                f.insert(name.clone(), cell(value));
            }
        }
        // Hoist the body's remaining local names to `none`, like the compiler's
        // hoisted `Env` fields; nested-function values bind when their statement runs.
        for name in dc::hoisted_names(&template.body) {
            frame
                .borrow_mut()
                .entry(name)
                .or_insert_with(|| cell(Value::None));
        }

        let cx = Ctx {
            frame: &frame,
            fid: template.file_id,
            func: Some(template),
        };
        match self.exec_stmts(&template.body, cx)? {
            Flow::Return(value) => Ok(value),
            // Falling off the end (or a checked-away stray bork/continue) yields none.
            _ => Ok(Value::None),
        }
    }

    /// Bind a call's arguments to a header as the compiler plans it
    /// ([`dc::Params::bind_plan`]), returning one value per binding slot. A
    /// default is evaluated only for a slot no argument reached.
    pub(crate) fn bind_args(
        &mut self,
        params: &dc::Params,
        args: Vec<Value>,
        kwargs: Vec<(String, Value)>,
        label: &str,
        fid: u32,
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
                dc::Slot::Default(default) => self.eval(default, Ctx::top(&scope(), fid))?,
            });
        }
        if let Some(rest) = plan.rest {
            bound.push(Value::list(args[rest].to_vec()));
        }
        Ok(bound)
    }

    /// Dispatch a method call: an object routes through its class's method table
    /// (walking its ancestry); any other receiver forwards to the runtime's
    /// collection methods, exactly like the compiled dispatcher.
    fn call_method(&mut self, recv: Value, name: &str, args: Vec<Value>) -> DogeResult<Value> {
        if !matches!(recv, Value::Object(_)) {
            return builtin_method(&recv, name, args, &mut |f, a| {
                self.call_value(f, a, Vec::new())
            });
        }
        let class_id = object_class_id(&recv)?;
        match self.resolve_method(class_id, name) {
            Some((template, def_class)) => {
                let label = format!("{}.{name}", self.classes[def_class as usize].name);
                self.call_user(&template, &[], args, Vec::new(), Some(recv), &label)
            }
            None => Err(doge_runtime::no_such_method(&recv, name)),
        }
    }

    /// `super.method(args)`: resolve `method` in the running method's parent class
    /// chain and call it with the current `self`.
    pub(crate) fn eval_super_call(
        &mut self,
        method: &str,
        args: &[dc::Expr],
        cx: Ctx,
    ) -> DogeResult<Value> {
        let (template, def_class, self_value) = self.super_target(method, cx).expect(
            "compiler bug: the checker allows super only in a method whose parent class defines it",
        );
        let args = self.eval_positional(args, &[], cx)?;
        let label = format!("{}.{method}", self.classes[def_class as usize].name);
        self.call_user(&template, &[], args, Vec::new(), Some(self_value), &label)
    }

    /// The method `super.method` names from `cx`, the class defining it, and the
    /// receiver to call it on.
    fn super_target(&self, method: &str, cx: Ctx) -> Option<(Rc<Template>, u32, Value)> {
        let parent = cx.func?.super_class?;
        let (template, def_class) = self.resolve_method(parent, method)?;
        let self_value = self.lookup(cx, "self")?.borrow().clone();
        Some((template, def_class, self_value))
    }

    /// The method named `name` callable on `class_id`: the nearest definition up
    /// its ancestry, with the class that defines it.
    pub(crate) fn resolve_method(&self, class_id: u32, name: &str) -> Option<(Rc<Template>, u32)> {
        let parent_of = |cid: u32| self.classes[cid as usize].parent;
        dc::walk_ancestry(class_id, parent_of, self.classes.len())
            .find_map(|cid| Some((self.classes[cid as usize].methods.get(name)?.clone(), cid)))
    }

    /// Construct an instance of `class_id`: build the object, then run its
    /// effective `init` (its own or the nearest inherited one) with `self` bound.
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
                self.call_user(&init, &[], args, kwargs, Some(object.clone()), label)?;
            }
            None => {
                // No init anywhere in the chain: construction takes no arguments.
                self.bind_args(&dc::Params::default(), args, kwargs, label, class.file_id)?;
            }
        }
        Ok(object)
    }

    /// A call to a module member: a stdlib function, or a user module's function or
    /// constructor.
    fn call_module_member(
        &mut self,
        module: ModuleRef,
        base: &str,
        member: &str,
        args: &[dc::Expr],
        kwargs: &[(String, dc::Expr)],
        cx: Ctx,
    ) -> DogeResult<Value> {
        match module {
            ModuleRef::Stdlib(m) => {
                let args = self.eval_positional(args, kwargs, cx)?;
                match self
                    .module_fn_ids
                    .get(&(m.name.to_string(), member.to_string()))
                {
                    Some(id) => self.call_id(*id, Vec::new(), args, Vec::new(), member),
                    None => Err(DogeError::attr_error(format!(
                        "{base} has no member {member}"
                    ))),
                }
            }
            ModuleRef::User(mfid) => {
                let (args, kwargs) = self.eval_args(args, kwargs, cx)?;
                if let Some(class_id) = self.class_id_in(mfid, member) {
                    let label = format!("{base}.{member}");
                    return self.construct(class_id, args, kwargs, &label);
                }
                let value = self
                    .global(mfid, member)
                    .map(|c| c.borrow().clone())
                    .ok_or_else(|| {
                        DogeError::attr_error(format!("{base} has no member {member}"))
                    })?;
                self.call_value(value, args, kwargs)
            }
        }
    }
}

/// Reject keyword arguments at a call whose callee is not known statically. The
/// checker reports the same message, so this fires only for an unchecked program.
fn positional_only<T>(kwargs: &[T]) -> DogeResult<()> {
    if kwargs.is_empty() {
        return Ok(());
    }
    Err(DogeError::type_error(dc::KEYWORD_DYNAMIC_MESSAGE))
}
