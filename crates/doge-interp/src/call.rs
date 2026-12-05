use std::borrow::Cow;

use doge_compiler as dc;
use doge_runtime::{
    callee_function, enter_call, exit_call, member_value, CallArgs, ClassConsts, DogeError,
    DogeResult, ErrorKind, Signature, Value,
};

use crate::{cell, Callable, Ctx, Flow, Interp, Locals, ModuleRef, NativeTarget, Template};

type EvaluatedArgs = (Vec<Value>, Vec<(String, Value)>);

/// A call: the outer error is a failure evaluating its callee or arguments,
/// located where it happened; the inner result is the call's own outcome.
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
            dc::Expr::Attr { obj, .. } if self.class_ref(obj, cx).is_some() => {
                let value = self.eval(callee, cx)?;
                self.call_with(value, (args, kwargs), cx)?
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
            return match self.read_name(cx, name, res) {
                Ok(value) => self.call_with(value, (args, kwargs), cx),
                Err(err) => Ok(Err(err)),
            };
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
            dc::Res::Class => self.class_named(cx.fid, name),
            _ => None,
        };
        if let Some(id) = builtin {
            let (args, kwargs) = self.eval_args(args, kwargs, cx)?;
            Ok(self.call_id(id, &[], args, kwargs, name))
        } else if let Some(class_id) = class {
            let (args, kwargs) = self.eval_args(args, kwargs, cx)?;
            Ok(self.construct(class_id, args, kwargs, name))
        } else {
            let message = format!("cannot call {name}: it is not a function");
            Ok(Err(DogeError::type_error(message)))
        }
    }

    #[inline(never)]
    fn call_attr(
        &mut self,
        obj: &dc::Expr,
        name: &str,
        (args, kwargs): (&[dc::Expr], &[(String, dc::Expr)]),
        cx: Ctx,
    ) -> Called {
        let recv = self.eval(obj, cx)?;
        let (args, kwargs) = self.eval_args(args, kwargs, cx)?;
        let consts = ClassConsts {
            class_of: &|ctor| self.class_of_ctor(ctor),
            read: &|cid| self.class_const(cid, name),
        };
        match member_value(&recv, name, &consts) {
            Some(Ok(callee)) => Ok(self.call_value(callee, args, kwargs)),
            Some(Err(err)) => Ok(Err(err)),
            None => Ok(self.call_method(recv, name, args, kwargs)),
        }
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

    fn eval_positional(&mut self, args: &[dc::Expr], cx: Ctx) -> DogeResult<Vec<Value>> {
        let mut out = Vec::with_capacity(args.len());
        args.iter()
            .try_for_each(|arg| self.push_arg(arg, &mut out, cx))?;
        Ok(out)
    }

    pub(crate) fn eval_args(
        &mut self,
        args: &[dc::Expr],
        kwargs: &[(String, dc::Expr)],
        cx: Ctx,
    ) -> DogeResult<EvaluatedArgs> {
        let positional = self.eval_positional(args, cx)?;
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
            let recv = m.receiver.clone();
            let method = m.method.clone();
            return self.call_method(recv, &method, args, kwargs);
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
        let callable = self.callable(id).clone();
        match callable.as_ref() {
            Callable::Native(native) => {
                let signature = runtime_signature(&native.signature);
                let args = call_args(args, kwargs);
                match native.target {
                    NativeTarget::Runtime(wrapper) => {
                        doge_runtime::call_native(&native.name, &signature, args, wrapper)
                    }
                    NativeTarget::Engine(wrapper) => {
                        doge_runtime::call_native(&native.name, &signature, args, |args| {
                            wrapper(args, self)
                        })
                    }
                    NativeTarget::PackZoom => {
                        doge_runtime::call_native(&native.name, &signature, args, |args| {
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
    pub(crate) fn call_user(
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

    /// Binds by the runtime's [`Signature::bind_filled`], one value per binding
    /// slot. A default is evaluated only for a slot no argument reached.
    pub(crate) fn bind_args(
        &mut self,
        params: &dc::Params,
        args: Vec<Value>,
        kwargs: Vec<(String, Value)>,
        label: &str,
    ) -> DogeResult<Vec<Value>> {
        let names: Vec<&str> = params.params.iter().map(|p| p.name.as_str()).collect();
        let signature = Signature::named(&names, params.required(), params.vararg.as_deref());
        signature.bind_filled(label, call_args(args, kwargs), |at| {
            match params
                .params
                .get(at)
                .and_then(|param| param.default.as_ref())
            {
                Some(default) => self.eval_default(default),
                None => Ok(Value::None),
            }
        })
    }

    /// A default is a literal: it reads no names, and a failure is located at the
    /// call that needed it.
    fn eval_default(&mut self, default: &dc::Expr) -> DogeResult<Value> {
        let sited = std::mem::replace(&mut self.unsited, true);
        let value = self.eval(default, Ctx::top(&Locals::default(), 0));
        self.unsited = sited;
        value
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
                let (args, kwargs) = self.eval_args(args, kwargs, cx)?;
                match self
                    .module_fn_ids
                    .get(&(m.name.to_string(), member.to_string()))
                {
                    Some(id) => self.call_id(*id, &[], args, kwargs, member),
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

/// Arguments as the runtime takes them.
pub(crate) fn call_args(args: Vec<Value>, kwargs: Vec<(String, Value)>) -> CallArgs {
    CallArgs {
        positional: args,
        keywords: kwargs
            .into_iter()
            .map(|(name, value)| (Cow::Owned(name), value))
            .collect(),
    }
}

/// The runtime's view of a native's compiler table entry.
fn runtime_signature(signature: &dc::NativeSignature) -> Signature<'static> {
    Signature {
        names: signature.names,
        required: signature.required,
        positional_only: signature.positional_only,
        rest: signature.rest,
        shape: signature.hint,
    }
}

/// What a call runs with besides its arguments: the cells a closure captured,
/// and its `fn_id` for a body that names the function itself.
type Callee<'a> = (&'a [crate::Cell], Option<usize>);
