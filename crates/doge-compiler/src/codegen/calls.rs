use super::scoped::spreads;
use super::*;
use crate::builtins::NativeSignature;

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
            return self.spread_call(callee, (args, kwargs), span, emit);
        }
        match callee {
            Expr::Ident { name, res, .. } => {
                self.named_call((name, *res), (args, kwargs), span, emit)
            }
            Expr::Attr { obj, name, .. } if self.class_ref(obj, emit).is_none() => {
                self.member_call(obj, name, (args, kwargs), span, emit)
            }
            // `f()()`, `xs[0]()`, `Class.NAME()`: called through the value the callee
            // evaluates to.
            _ => {
                let callee_val = self.expr(callee, emit);
                self.indirect_call(&callee_val, (args, kwargs), span, emit)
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
                let callee_val = self.resolve_read(emit, name, res, span);
                self.indirect_call(&callee_val, (args, kwargs), span, emit)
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
                return self.module_call(module, name, (args, kwargs), span, emit);
            }
            Some(Import::User(fid)) => {
                return self.user_module_call(fid, name, (args, kwargs), span, emit);
            }
            None => {}
        }
        self.method_call(obj, name, (args, kwargs), span, emit)
    }

    /// Call a value through `call_value`. The call is fallible and routed through
    /// [`Codegen::fail`].
    pub(super) fn indirect_call(
        &self,
        callee_val: &str,
        arguments: (&[Expr], &[(String, Expr)]),
        span: Span,
        emit: &Emit,
    ) -> String {
        self.value_call(callee_val, &self.call_args(arguments, emit), span, emit)
    }

    /// [`Codegen::indirect_call`] with the arguments already built.
    pub(super) fn value_call(
        &self,
        callee_val: &str,
        args: &str,
        span: Span,
        emit: &Emit,
    ) -> String {
        emit.uses_call_value.set(true);
        self.fail(
            emit,
            format!("call_value({callee_val}, {args}, &mut *env)"),
            span,
        )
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
        if class.is_builtin() {
            emit.uses_builtin_classes.set(true);
            emit.builtin_ctors.borrow_mut().insert(class.id);
        }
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
        (args, kwargs): (&[Expr], &[(String, Expr)]),
        span: Span,
        emit: &Emit,
    ) -> String {
        let func = module.func(member).expect(
            "compiler bug: the checker rejects calling a module member that is not a function",
        );
        if !kwargs.is_empty() {
            let (prelude, refs) = self.bound_refs(func.signature(), (args, kwargs), emit);
            let mut parts = or_none(refs);
            if func.engine {
                parts = format!("{parts}, {}", emit.engine());
            }
            let call = self.fail(emit, format!("{}({parts})", func.runtime_fn), span);
            return format!("{{ {prelude}{call} }}");
        }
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
        if func.engine {
            parts.push(emit.engine().to_string());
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
            let read = format!(
                "global_get(&env.{}, \"{}\")",
                field_name(fid, member),
                escape_str(member)
            );
            let callee = self.fail(emit, read, span);
            return self.indirect_call(&callee, arguments, span, emit);
        }
        let params = emit.index.file(fid).funcs.get(member).expect(
            "compiler bug: the checker rejects calling a module member that is not a function",
        );
        let (prelude, parts) = self.resolve_args(params, arguments, span, emit);
        let target = func_wrapper(fid, member);
        self.finish_call(emit, &prelude, parts, &target, span)
    }

    /// `super.method(args)` in a method of `class`, or in code written there:
    /// resolve `method` statically to the nearest ancestor of the class that
    /// defines it, then call that ancestor's `mf_` wrapper with the method's
    /// `self`, reached at `receiver`.
    pub(super) fn super_call(
        &self,
        (method, class, receiver): (&str, Option<&str>, Res),
        (args, kwargs): (&[Expr], &[(String, Expr)]),
        span: Span,
        emit: &Emit,
    ) -> String {
        let class = class
            .and_then(|name| emit.index.class_in(emit.file_id, name))
            .expect("compiler bug: the checker rejects super outside a method");
        let parent = class
            .parent
            .and_then(|pid| emit.index.class(pid))
            .expect("compiler bug: the checker rejects super in a class without a parent");
        let (def, params) = emit
            .index
            .resolve_method(parent, method)
            .expect("compiler bug: the checker rejects super to a method no parent defines");
        let receiver = self.resolve_read(emit, "self", receiver, Span::default());
        if spreads(args) {
            emit.uses_method_call.set(true);
            let call = format!(
                "{}({receiver}, CallArgs::from({}), &mut *env)",
                method_arm(def.id, method),
                self.call_args((args, kwargs), emit)
            );
            return self.fail(emit, call, span);
        }
        let (prelude, mut parts) = self.resolve_args(params, (args, kwargs), span, emit);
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
        if !kwargs.is_empty() || matches!(builtin.shape, BuiltinShape::Engine | BuiltinShape::Shows)
        {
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
            BuiltinShape::Engine | BuiltinShape::Shows => {
                unreachable!("compiler bug: an engine builtin binds above")
            }
        }
    }

    /// A builtin call with keyword arguments, or one that needs the engine,
    /// its arguments bound by [`Codegen::bound_refs`].
    fn bound_builtin_call(
        &self,
        builtin: &crate::builtins::BuiltinFn,
        (args, kwargs): (&[Expr], &[(String, Expr)]),
        span: Span,
        emit: &Emit,
    ) -> String {
        let (prelude, refs) = self.bound_refs(builtin.signature(), (args, kwargs), emit);
        let runtime_fn = builtin.runtime_fn;
        let call = match builtin.shape {
            BuiltinShape::Fallible => format!("{runtime_fn}({})", or_none(refs)),
            BuiltinShape::Engine => {
                emit.uses_engine.set(true);
                format!(
                    "{runtime_fn}({}, &mut DISPATCH.engine(&mut *env))",
                    or_none(refs)
                )
            }
            BuiltinShape::Shows => format!("{runtime_fn}({}, {})", or_none(refs), emit.engine()),
            BuiltinShape::Optional => match refs.into_iter().next().flatten() {
                Some(arg) => format!("{runtime_fn}(Some({arg}))"),
                None => format!("{runtime_fn}(None)"),
            },
            BuiltinShape::Infallible | BuiltinShape::Range | BuiltinShape::Variadic => {
                unreachable!("compiler bug: {} takes no keyword arguments", builtin.name)
            }
        };
        let call = self.fail(emit, call, span);
        format!("{{ {prelude}{call} }}")
    }

    /// A native call's arguments bound to `signature` the way the checker bound
    /// them: each is evaluated into a `let` in written order, then passed by
    /// reference to the parameter it binds; `None` for an omitted one.
    fn bound_refs(
        &self,
        signature: NativeSignature,
        (args, kwargs): (&[Expr], &[(String, Expr)]),
        emit: &Emit,
    ) -> (String, Vec<Option<String>>) {
        let names: Vec<&str> = kwargs.iter().map(|(name, _)| name.as_str()).collect();
        let Ok(slots) = signature.bind(args.len(), &names) else {
            unreachable!(
                "compiler bug: the checker rejects a native call whose arguments do not bind"
            );
        };
        let prelude = args
            .iter()
            .chain(kwargs.iter().map(|(_, value)| value))
            .enumerate()
            .map(|(i, arg)| format!("let __a{i} = {}; ", self.expr(arg, emit)))
            .collect();
        let refs = slots
            .iter()
            .map(|slot| slot.map(|i| format!("&__a{i}")))
            .collect();
        (prelude, refs)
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

/// Bound arguments as a native's parameter list, an omitted one as `none`.
fn or_none(refs: Vec<Option<String>>) -> String {
    refs.into_iter()
        .map(|arg| arg.unwrap_or_else(|| "&Value::None".to_string()))
        .collect::<Vec<_>>()
        .join(", ")
}
