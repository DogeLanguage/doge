use super::*;

/// Every call reaching codegen passed the checker (`check/calls.rs`): its callee
/// resolves, and its arguments fit what that callee accepts. A broken invariant
/// here is a compiler bug, never a user error.
impl Codegen {
    /// A call expression at `span`, where a failing call is located.
    pub(super) fn call(
        &self,
        callee: &Expr,
        (args, kwargs): (&[Expr], &[(String, Expr)]),
        span: Span,
        emit: &Emit,
    ) -> String {
        if spreads(args) {
            positional_only(kwargs);
            return self.spread_call(callee, args, span, emit);
        }
        match callee {
            Expr::Ident { name, res, .. } => {
                self.named_call((name, *res), (args, kwargs), span, emit)
            }
            Expr::Attr { obj, name, .. } => self.member_call(obj, name, (args, kwargs), span, emit),
            // `f()()`, `xs[0]()`: called through the value the callee evaluates to.
            _ => {
                positional_only(kwargs);
                let callee_val = self.expr(callee, emit);
                self.indirect_call(&callee_val, args, span, emit)
            }
        }
    }

    /// `name(args)`, as the resolver bound `name`: a builtin, a top-level
    /// function, or a constructor is called directly, a variable through its value.
    fn named_call(
        &self,
        (name, res): (&str, Res),
        (args, kwargs): (&[Expr], &[(String, Expr)]),
        span: Span,
        emit: &Emit,
    ) -> String {
        match res {
            Res::Builtin(_) => self.builtin_call(name, (args, kwargs), span, emit),
            Res::Function(_) => {
                let params =
                    emit.table().funcs.get(name).expect(
                        "compiler bug: a resolved top-level function is in its file's table",
                    );
                let (prelude, parts) = self.resolve_args(params, (args, kwargs), span, emit);
                let target = func_wrapper(emit.file_id, name);
                self.finish_call(emit, &prelude, parts, &target, span)
            }
            Res::Class => {
                let class = emit
                    .class(name)
                    .expect("compiler bug: a resolved class is in its file's index");
                self.constructor_call(class, (args, kwargs), span, emit)
            }
            Res::Local(_) | Res::Cell(_) | Res::Global(_) | Res::GlobalCell(_) => {
                positional_only(kwargs);
                let callee_val = self.resolve_read(emit, name, res, span);
                self.indirect_call(&callee_val, args, span, emit)
            }
            Res::Module | Res::Unresolved => {
                unreachable!("compiler bug: the checker rejects calling {name}")
            }
        }
    }

    /// `obj.name(args)`: a member of an imported module (`nerd.sqrt(16)`,
    /// `utils.square(6)`), else a method call dispatched at run time.
    fn member_call(
        &self,
        obj: &Expr,
        name: &str,
        (args, kwargs): (&[Expr], &[(String, Expr)]),
        span: Span,
        emit: &Emit,
    ) -> String {
        match emit.import(obj) {
            Some(Import::Stdlib(module)) => {
                positional_only(kwargs);
                return self.module_call(module, name, args, span, emit);
            }
            Some(Import::User(fid)) => {
                return self.user_module_call(fid, name, (args, kwargs), span, emit);
            }
            None => {}
        }
        positional_only(kwargs);
        emit.uses_method_call.set(true);
        let recv = self.expr(obj, emit);
        let call = format!(
            "call_method({recv}, \"{}\", {}, &mut *env)",
            escape_str(name),
            self.arg_values(args, emit)
        );
        self.fail(emit, call, span)
    }

    /// The `Vec<Value>` of a call's evaluated arguments.
    fn arg_values(&self, args: &[Expr], emit: &Emit) -> String {
        let parts = args.iter().map(|arg| self.expr(arg, emit)).collect();
        sequence(parts, later_may_fail(args))
    }

    /// Call a value through `call_value`. The call is fallible and routed through
    /// [`Codegen::fail`].
    pub(super) fn indirect_call(
        &self,
        callee_val: &str,
        args: &[Expr],
        span: Span,
        emit: &Emit,
    ) -> String {
        self.value_call(callee_val, &self.arg_values(args, emit), span, emit)
    }

    /// [`Codegen::indirect_call`] with the arguments' `Vec<Value>` already built.
    fn value_call(&self, callee_val: &str, args: &str, span: Span, emit: &Emit) -> String {
        emit.uses_call_value.set(true);
        self.fail(
            emit,
            format!("call_value({callee_val}, {args}, &mut *env)"),
            span,
        )
    }

    /// A call with a `many` spread among its arguments binds them when it runs:
    /// a method through `call_method`, any other callee through its value.
    fn spread_call(&self, callee: &Expr, args: &[Expr], span: Span, emit: &Emit) -> String {
        if let Expr::Attr { obj, name, .. } = callee {
            if emit.import(obj).is_none() {
                emit.uses_method_call.set(true);
                let recv = self.expr(obj, emit);
                let call = format!(
                    "call_method({recv}, \"{}\", {}, &mut *env)",
                    escape_str(name),
                    self.spread_values(args, emit)
                );
                return self.fail(emit, call, span);
            }
        }
        let callee_val = self.expr(callee, emit);
        self.value_call(&callee_val, &self.spread_values(args, emit), span, emit)
    }

    /// The `Vec<Value>` of a call's arguments, each spread's List items in its
    /// place. A spread of anything but a List fails at the spread.
    fn spread_values(&self, args: &[Expr], emit: &Emit) -> String {
        let mut out = format!("{{ let mut __args = Vec::with_capacity({}); ", args.len());
        for arg in args {
            match arg {
                Expr::Spread { expr, span } => {
                    let value = self.expr(expr, emit);
                    let spread = self.fail(
                        emit,
                        "spread_into(&mut __args, __spread)".to_string(),
                        *span,
                    );
                    out.push_str(&format!("let __spread = {value}; {spread}; "));
                }
                _ => out.push_str(&format!(
                    "let __arg = {}; __args.push(__arg); ",
                    self.expr(arg, emit)
                )),
            }
        }
        out.push_str("__args }");
        out
    }

    /// A constructor call `n_<id>(args…, &mut *env)` for `class`, resolving
    /// `args`/`kwargs` against its effective `init` header.
    pub(super) fn constructor_call(
        &self,
        class: &Class,
        arguments: (&[Expr], &[(String, Expr)]),
        span: Span,
        emit: &Emit,
    ) -> String {
        let init_params = emit.index.init_params(class);
        let (prelude, parts) = self.resolve_args(init_params, arguments, span, emit);
        let target = format!("{CTOR_PREFIX}{}", class.id);
        self.finish_call(emit, &prelude, parts, &target, span)
    }

    /// A stdlib member call `module.member(args)`: `{runtime_fn}(&a0, &a1, …)`
    /// through the fail suffix.
    pub(super) fn module_call(
        &self,
        module: &Module,
        member: &str,
        args: &[Expr],
        span: Span,
        emit: &Emit,
    ) -> String {
        let func = module.func(member).expect(
            "compiler bug: the checker rejects calling a module member that is not a function",
        );
        let max_arity = func.max_arity();
        if args.len() < func.arity || args.len() > max_arity {
            unreachable!("compiler bug: the checker rejects a module call with the wrong arity");
        }
        // The pup rebuilds its own world from the globals snapshot and runs the
        // call there through the trampoline.
        if func.runtime_fn == crate::stdlib::PACK_ZOOM_RUNTIME_FN {
            emit.uses_pup_entry.set(true);
            let f = self.expr(&args[0], emit);
            let job = self.expr(&args[1], emit);
            let call = format!("pack_zoom(pup_entry, &ZOOM, &zoom_globals(&*env), &{f}, &{job})");
            return self.fail(emit, call, span);
        }
        let mut parts: Vec<String> = args
            .iter()
            .map(|arg| format!("&{}", self.expr(arg, emit)))
            .collect();
        // An omitted trailing optional argument reaches the runtime as `Value::None`.
        while parts.len() < max_arity {
            parts.push("&Value::None".to_string());
        }
        let call = format!("{}({})", func.runtime_fn, parts.join(", "));
        self.fail(emit, call, span)
    }

    /// A user module member call `utils.square(args)`: a constructor for one of
    /// the module's classes, a direct call to its function's mangled wrapper, or a
    /// call through one of its constants' values.
    pub(super) fn user_module_call(
        &self,
        fid: u32,
        member: &str,
        arguments: (&[Expr], &[(String, Expr)]),
        span: Span,
        emit: &Emit,
    ) -> String {
        if let Some(class) = emit.index.class_in(fid, member) {
            return self.constructor_call(class, arguments, span, emit);
        }
        if emit.index.file(fid).consts.contains(member) {
            positional_only(arguments.1);
            let read = format!(
                "global_get(&env.{}, \"{}\")",
                field_name(fid, member),
                escape_str(member)
            );
            let callee = self.fail(emit, read, span);
            return self.indirect_call(&callee, arguments.0, span, emit);
        }
        let params = emit.index.file(fid).funcs.get(member).expect(
            "compiler bug: the checker rejects calling a module member that is not a function",
        );
        let (prelude, parts) = self.resolve_args(params, arguments, span, emit);
        let target = func_wrapper(fid, member);
        self.finish_call(emit, &prelude, parts, &target, span)
    }

    /// `super.method(args)` inside a method body: resolve `method` statically to
    /// the nearest ancestor of the enclosing class that defines it, then call that
    /// ancestor's `mf_` wrapper with the current `self` as the receiver.
    pub(super) fn super_call(
        &self,
        method: &str,
        args: &[Expr],
        span: Span,
        emit: &Emit,
    ) -> String {
        let class = emit
            .current_class
            .and_then(|id| emit.index.class(id))
            .expect("compiler bug: the checker rejects super outside a method");
        let parent = class
            .parent
            .and_then(|pid| emit.index.class(pid))
            .expect("compiler bug: the checker rejects super in a class without a parent");
        let (def, params) = emit
            .index
            .resolve_method(parent, method)
            .expect("compiler bug: the checker rejects super to a method no parent defines");
        let receiver = self.resolve_read(emit, "self", emit.self_res, Span::default());
        if spreads(args) {
            emit.uses_method_call.set(true);
            let call = format!(
                "{}({receiver}, {}, &mut *env)",
                method_arm(def.id, method),
                self.spread_values(args, emit)
            );
            return self.fail(emit, call, span);
        }
        let (prelude, mut parts) = self.resolve_args(params, (args, &[]), span, emit);
        parts.insert(0, receiver);
        let target = format!("{METHOD_PREFIX}{}_{method}", def.id);
        self.finish_call(emit, &prelude, parts, &target, span)
    }

    pub(super) fn builtin_call(
        &self,
        name: &str,
        (args, kwargs): (&[Expr], &[(String, Expr)]),
        span: Span,
        emit: &Emit,
    ) -> String {
        let builtin = crate::builtins::builtin(name)
            .expect("compiler bug: builtin_call on a name that is not a builtin");
        if !kwargs.is_empty() || builtin.shape == BuiltinShape::Engine {
            return self.bound_builtin_call(builtin, (args, kwargs), span, emit);
        }
        if !builtin.accepts(args.len()) {
            unreachable!("compiler bug: the checker rejects a builtin call with the wrong arity");
        }
        let one = "&Value::int(1i64)";
        match builtin.shape {
            BuiltinShape::Fallible => {
                let mut refs: Vec<String> = args
                    .iter()
                    .enumerate()
                    .map(|(at, arg)| {
                        let later_call = args[at + 1..].iter().any(contains_call);
                        self.operand(arg, emit, later_call)
                    })
                    .collect();
                refs.resize(builtin.max_arity, "&Value::None".to_string());
                let call = format!("{}({})", builtin.runtime_fn, refs.join(", "));
                self.fail(emit, call, span)
            }
            BuiltinShape::Infallible => {
                let arg = self.operand(&args[0], emit, false);
                format!("{}({arg})", builtin.runtime_fn)
            }
            BuiltinShape::Range => {
                let mut parts: Vec<String> = args
                    .iter()
                    .map(|arg| format!("&{}", self.expr(arg, emit)))
                    .collect();
                if parts.len() == 1 {
                    parts.insert(0, "&Value::int(0i64)".to_string());
                }
                if parts.len() == 2 {
                    parts.push(one.to_string());
                }
                self.fail(emit, format!("range({})", parts.join(", ")), span)
            }
            BuiltinShape::Optional if args.is_empty() => {
                self.fail(emit, format!("{}(None)", builtin.runtime_fn), span)
            }
            BuiltinShape::Optional => self.fail(
                emit,
                format!(
                    "{}(Some(&{}))",
                    builtin.runtime_fn,
                    self.expr(&args[0], emit)
                ),
                span,
            ),
            BuiltinShape::Variadic => {
                let parts: Vec<String> = args.iter().map(|arg| self.expr(arg, emit)).collect();
                self.fail(
                    emit,
                    format!("{}(&[{}])", builtin.runtime_fn, parts.join(", ")),
                    span,
                )
            }
            BuiltinShape::Engine => unreachable!("compiler bug: an engine builtin binds above"),
        }
    }

    /// A builtin call with keyword arguments, or one that needs the engine: each
    /// argument is evaluated into a `let` in written order, then passed to the
    /// parameter it binds, an omitted one as `none`.
    fn bound_builtin_call(
        &self,
        builtin: &crate::builtins::BuiltinFn,
        (args, kwargs): (&[Expr], &[(String, Expr)]),
        span: Span,
        emit: &Emit,
    ) -> String {
        let names: Vec<&str> = kwargs.iter().map(|(name, _)| name.as_str()).collect();
        let Ok(slots) = builtin.bind(args.len(), &names) else {
            unreachable!(
                "compiler bug: the checker rejects a builtin call whose arguments do not bind"
            );
        };
        let prelude: String = args
            .iter()
            .chain(kwargs.iter().map(|(_, value)| value))
            .enumerate()
            .map(|(i, arg)| format!("let __a{i} = {}; ", self.expr(arg, emit)))
            .collect();
        let runtime_fn = builtin.runtime_fn;
        let refs = || -> Vec<String> {
            slots
                .iter()
                .map(|slot| slot.map_or("&Value::None".to_string(), |i| format!("&__a{i}")))
                .collect()
        };
        let call = match builtin.shape {
            BuiltinShape::Fallible => format!("{runtime_fn}({})", refs().join(", ")),
            BuiltinShape::Engine => {
                emit.uses_engine.set(true);
                format!(
                    "{runtime_fn}({}, &mut DISPATCH.engine(&mut *env))",
                    refs().join(", ")
                )
            }
            BuiltinShape::Optional => match slots.first().copied().flatten() {
                Some(i) => format!("{runtime_fn}(Some(&__a{i}))"),
                None => format!("{runtime_fn}(None)"),
            },
            BuiltinShape::Infallible | BuiltinShape::Range | BuiltinShape::Variadic => {
                unreachable!("compiler bug: {} takes no keyword arguments", builtin.name)
            }
        };
        let call = self.fail(emit, call, span);
        format!("{{ {prelude}{call} }}")
    }

    /// Emit a call's arguments in binding order, as [`Params::bind_plan`] binds
    /// them. When keyword arguments may reorder the slots, or a later argument
    /// can fail while earlier ones are held, each argument is evaluated into a
    /// `let` in written order; the returned prelude is empty otherwise. A default
    /// that fails is located at the call `span`.
    pub(super) fn resolve_args(
        &self,
        params: &Params,
        (args, kwargs): (&[Expr], &[(String, Expr)]),
        span: Span,
        emit: &Emit,
    ) -> (String, Vec<String>) {
        let names: Vec<&str> = kwargs.iter().map(|(name, _)| name.as_str()).collect();
        let plan = params
            .bind_plan(args.len(), &names)
            .expect("compiler bug: the checker rejects a call whose arguments do not bind");
        let written: Vec<String> = args
            .iter()
            .chain(kwargs.iter().map(|(_, value)| value))
            .map(|arg| self.expr(arg, emit))
            .collect();
        let in_place = kwargs.is_empty() && !later_may_fail(args);
        let (prelude, values) = if in_place {
            (String::new(), written)
        } else {
            let prelude = written
                .iter()
                .enumerate()
                .map(|(i, value)| format!("let __a{i} = {value}; "))
                .collect();
            (
                prelude,
                (0..written.len()).map(|i| format!("__a{i}")).collect(),
            )
        };
        let mut out: Vec<String> = plan
            .slots
            .iter()
            .map(|slot| match *slot {
                Slot::Arg(i) => values[i].clone(),
                Slot::Kw(j) => values[args.len() + j].clone(),
                Slot::Default(default) => {
                    let mode = emit.site_mode.replace(SiteMode::Call(span));
                    let value = self.expr(default, emit);
                    emit.site_mode.set(mode);
                    value
                }
            })
            .collect();
        if let Some(rest) = plan.rest {
            out.push(format!("Value::list(vec![{}])", values[rest].join(", ")));
        }
        (prelude, out)
    }

    /// Assemble a direct call from resolved argument expressions: append `env`,
    /// apply the fail suffix, and wrap in a block when a `let` prelude is present.
    pub(super) fn finish_call(
        &self,
        emit: &Emit,
        prelude: &str,
        mut parts: Vec<String>,
        target: &str,
        span: Span,
    ) -> String {
        parts.push("&mut *env".to_string());
        let call = self.fail(emit, format!("{target}({})", parts.join(", ")), span);
        if prelude.is_empty() {
            call
        } else {
            format!("{{ {prelude}{call} }}")
        }
    }
}

/// Whether a `many` spread passes some of a call's arguments.
fn spreads(args: &[Expr]) -> bool {
    args.iter().any(|arg| matches!(arg, Expr::Spread { .. }))
}

/// Keyword arguments only reach a callee known at compile time; the checker
/// rejects them everywhere a call dispatches at runtime.
fn positional_only(kwargs: &[(String, Expr)]) {
    if !kwargs.is_empty() {
        unreachable!("compiler bug: the checker rejects keyword arguments on a runtime call");
    }
}
